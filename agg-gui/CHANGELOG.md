# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [Unreleased]

### Added

- `touch_points::take_landed` gives every finger that came down since the last call, so that a
  widget that polls `touch_points::active` once a frame does not miss a tap shorter than one.

### Fixed

- A held Backspace on the on-screen keyboard deletes at the speed of Android's own keyboard: it
  starts after 400 ms (was 450), repeats 20 times a second (was at most 14, and fewer the slower
  the app's frames), and after 20 repeats deletes two characters each time. Word suggestions
  wait until the key is let go, so searching for them no longer slows the deletion. It keeps that
  speed in a form where nothing else moves; there it deleted only when the caret blinked.
- The on-screen keyboard's keys show their letters in an app that never calls `set_system_font`:
  they are drawn in the focused text widget's own font. The keys came up blank there.

## [0.11.3] - 2026-12-31

### Added

- `physical_key` tells which key a `KeyDown` or `KeyUp` is of, whatever it types: Shift and Option
  change an event's `key` while the key is down, so an app that tracks held keys could lose one or
  keep it. A shell of your own delivers key events inside `with_physical_key`;
  `winit_adapter::physical_key` names winit's keys for it.

## [0.11.2] - 2026-12-31

### Security

- Native builds no longer need the old `rsa`, `crypto-bigint`, `curve25519-dalek` and
  `rustls-webpki`, which have known holes. They came with `fetch_bytes` and Markdown's remote
  pictures. `rustls-rustcrypto` is 0.1.0-pre.0 (it was 0.0.2-alpha), pinned to exactly that
  pre-release. `ureq` 3.6.1 is the oldest accepted, so that `rustls` is at least 0.23.48.
- On Linux and the BSDs, the `system-theme` feature no longer brings zbus 4 and zvariant 4, which
  have known holes: `dark-light` is 3 (it was 1). An app whose `Cargo.lock` already holds zbus 5
  runs `cargo update -p zbus -p zvariant`, to be at 5.19.2 and 5.15.2 or later.

### Added

- Pictures (`draw_image_rgba`, `draw_image_rgba_arc`, `draw_image_rgba_corners` and the rest) drawn
  under `CompOp::Plus` add their light to what is behind them, for fire and glows. They ignored the
  blend mode.

### Changed

- On Linux and the BSDs, `detect_system_theme` follows the desktop portal's light or dark setting,
  which it could not read before. It no longer guesses from KDE's colors file or the GNOME theme's
  name, so a desktop without a portal that has the Settings `ReadOne` call reads as Light.
- On macOS, `detect_system_theme` reads the user's setting, so an appearance the app sets on itself
  no longer changes the answer.

## [0.11.1] - 2026-12-31

### Fixed

- On the GPU, edges between corners in line are soft, in shapes and in turned text. The side of an
  'H's stem, whose corners are in line with the ends of the bar, could be hard and stepped.

## [0.11.0] - 2026-12-30

### Breaking

- `AccessNode`, `AccessSnapshotNode` and `AccessUpdate` can no longer be sent to another thread
  (`Send`), since a text's lines are shared. Map them for the platform on the thread that owns the
  `AccessTree`.
- A shell of your own also sends on the new `AccessUpdate::runs`, and hands selections to
  `AccessTree::select_text`. Without that, its clients are not told of any text.
- Text widgets are reported as what they are, where they were `AccessRole::Unknown`: a test looks
  for `TextInput`, `PasswordInput`, `MultilineTextInput` or `SpinButton` now.
- `SegmentedControl` is reported as a `RadioGroup`, where it was `Unknown` with its labels, and
  `DocumentTabs` as a `TabList`, where it was a `Group`. `TabView` is a `Group` around its page now.

### Added

- `tilt::is_refused` tells an app the user refused the motion sensor, which a browser may never ask
  about again; a shell reports it with `tilt::set_refused`.
- Screen readers can read and edit text: `TextField`, `TextArea`, `NumberEdit` and `DragValue`
  report their text, caret and selection, and take a new selection or a new text. An app only names
  them (`with_access_name`); a placeholder is not a name. A new text goes through the widget's
  filters, is one undo step and calls `on_change` once; on a widget without the focus it calls
  `on_edit_complete` at once. A masked password is reported as bullets. Of a text over
  `ACCESS_TEXT_LIMIT` (100 KB) a part around the caret and the view is reported, and it can't be
  replaced as a whole this way. Caret suggestion lists are read, moved through and picked from. A
  click asked of a `DragValue` opens its edit.
  - For widgets of your own there are `AccessNode::with_text`, `with_placeholder` and
    `with_read_only`, `AccessText`, `AccessTextLine`, `AccessMask` and `access_word_starts`, and the
    actions `SetText` and `SetTextSelection`.
  - A widget that names an `active_child` can be asked for `AccessAction::Focus` with no part. Return
    `false` if its keys are always on a part.
- The suggestion Enter or Tab would accept is spoken as a suggestion list opens and as typing
  changes it, while the keyboard focus stays in the text. A widget of your own has the same with
  `AccessNode::with_live`: its name is spoken when it changes, wherever the focus is.
- Screen readers can read and operate `SegmentedControl`, `TabView` and `DocumentTabs`: which one is
  selected, how many there are, and for documents a "Close" button after each tab and whether it is
  unsaved, missing or a preview. Name the first two with `with_access_name`. An app that is not in
  English gives `DocumentTabs` its words with the new `with_access_names`. For widgets of your own
  there are `AccessRole::TabList` and `AccessRole::Tab`.
- The tabs of a `TabView` work with the keyboard. Tab stops at the bar, where Left, Right, Home and
  End show another page, and goes on to the action button, which Enter and Space press. The part that
  has the keys has a focus ring, and a screen reader is told of it. A click on a tab gives the bar no
  focus, as before.
- `TableBuilder::frozen_columns` keeps the first columns of a `Table` at the left edge, in the
  header and the rows, while the others scroll sideways under them. Clicks, hover and resizing go by
  what is seen, and existing cell and header painters work unchanged: their `rect` says where the
  cell is painted. While the frozen columns would leave less than 48 pixels of the view for the
  others, all columns scroll, so that every one can be reached.
- Screen readers can read and operate a `Table`. Say what its cells hold with
  `TableBuilder::cell_text` and `TableBuilder::header_text`, and name it with `with_access_name`;
  without `cell_text` only the table itself is reported. A click on a row, cell or header does what
  the mouse does, and with a `TableKeyboard` moving to a row makes it the current one. Only the rows
  near the view are asked for their text, however many there are. An app that sorts or filters its
  rows gives them ids with `TableBuilder::row_id`, so that the user stays on the same row. One whose
  rows change uses `rows_provider`, which is now also asked while a screen reader reads or acts.
- `TableBuilder::header_state` says what a `Table`'s column header shows besides its title, such as
  "Sorted ascending". A screen reader reads it with the header, not with each cell of the column.
- `AccessRole::Table`, `Row`, `Cell` and `ColumnHeader`, for tables of your own.
- A widget that folds its children into its `AccessNode` and takes no focus itself can be focused by
  a screen reader when a widget inside it can: that one gets the focus, and it is reported as the
  outer widget's, or its active part's.
- `Table` has a `WidgetBase`, so `with_access_name`, `with_tooltip` and `with_origin` work on it.
  Directly in an `AbsoluteLayout` or `GroupBox` it is now placed by `with_origin`, as other widgets
  are, and no longer where `set_bounds` put it.
- `grid::GridView::mirrored` runs a grid's columns from right to left, as in a sheet of Hebrew or
  Arabic. Spans, areas, panes and hits are where things are on screen, so painting and hit testing
  need no change.
- `grid::LineSizes::space_before` keeps a line of a grid apart from the one before it: the margins
  between the pages of a sheet, or room above each group of a list. It is 0 unless you say otherwise.
- `draw_ctx::defaults::append_arc_for`, `append_circle_for` and `append_rounded_rect_for`, for a renderer of
  your own: they divide a round shape for the transform it will be drawn through, which
  `curve_approximation_scale` measures. `GlyphCache::get_or_insert_smoothed` gives a glyph with a
  smoothed edge, made under a `GlyphStretch`.
- `Widget::modal_keeps_focus`: a modal widget of your own that has several controls returns `true`, so
  that Tab goes round them. The default is `false`, for a popup, which Tab leaves.

### Changed

- Tab stops at the bar of a `TabView` before the widgets of its page, and once more at its action
  button, and `App::focus_first` goes to the bar when the view comes first. A test of your app that
  counts Tab presses, or expects the first one to reach a widget in the page, needs one or two more.
- A `TabView` with two tabs or more has one more child, the last: an invisible widget that holds the
  pages not on show, which were not in the tree before. The page on show is still the first child and
  the sidebar the second. So a page not on show is listed in the inspector, `find_widget_by_id`,
  `find_widget_by_type` and GUI automation can find what is in it, a `WidgetAnchor` keeps following
  it, and it hears the events for every widget (`WindowActivated`, `WindowDeactivated`,
  `FileDragLeave`). It is not laid out, as before.
- A press ends as its widget is hidden, by a `Conditional`, a `TabView`, a `Window` that has faded out
  or an `is_visible` of your own: at the next layout the widget that holds the mouse gets
  `Event::MouseCaptureLost`, where it kept getting the moves and the release out of sight, and could
  click there. The release goes to no widget, nor to the one in its place. So a widget of your own
  that keeps a press or a drag has to end it on `Event::MouseCaptureLost` too, not only on `MouseUp`,
  or it comes back still pressed. A drag of your own that
  has to go on while its widget is hidden must be held by a widget that stays visible.
- While a `ModalSheet` shows, Tab and Ctrl+Tab go round its own widgets, also in one made with
  `with_key_passthrough`. Tab was lost there, and Ctrl+Tab went on to the widgets behind the sheet.
- A `Tooltip` takes no focus itself. A control in one was two Tab stops, the first of which took no
  keys: a test of your app that counts Tab presses needs one fewer for each.
- `find_widget_by_id`, `find_widget_by_id_mut` and `find_widget_by_type` prefer a widget outside
  hidden subtrees, where they took the first in paint order.
- `TextArea::selection()`, `TextArea::selected_text()` and its `Widget::text_selection` give ends
  between two characters, also when the app put the caret inside one.
- A word broken by `MarkdownView::with_break_long_words`, and a paragraph cut by
  `Label::with_break_long_words`, is remembered, so a layout measures only the text that is new to
  it, and text added to a long view or label costs only what it adds.
- `MarkdownView::with_html_as_text(true)` breaks the line at `<br>`, `<br/>` and `<br />`, in table
  cells too, where it showed them as text. Copied text has the break. Of a run of them only three
  count.
- `Rebuilder` builds the new child before it drops the old one. What a widget does when it is dropped
  comes after its successor was made.

### Fixed

- Symbols typed with AltGr (`@`, `{`, `€`) reach text fields in browsers on Windows, which report the
  key as Ctrl and Alt together. A field took them for shortcuts and dropped them.
- Circles, arcs and rounded rectangles drawn larger than their own units, through a scale or a zoom,
  are round. They showed the corners of the segments they are made of.
- A disabled ghost button stays clear, with its label and icon dimmed. It was drawn as a filled box.
- `GlyphCache` has a bound (about 20 MB) and is emptied when it is met. It grew without end while text
  was zoomed.
- The keyboard focus, the pointer and a held press stay in their place when a list whose widgets have
  a `WidgetBase` is dropped and built again. The app knew widgets by their heap address alone, and new
  rows often get the old ones' addresses in another order: Enter could press another row's button, and
  what was typed into a field could go nowhere. So a widget of your own that takes the focus should
  embed a `WidgetBase`: without one, the focus is still looked for by its address in the whole tree
  when it isn't where it was, and can go to another widget. A container without one is known by the
  first few widgets in it that have one: if a list moves it and fills it with new widgets in one go,
  it needs a `WidgetBase` of its own for the focus to follow it. `WidgetId` and `WidgetAnchor` tell
  widgets apart in the same way.
- A hidden `TabView` sidebar is not visible any more, where it only had no size. The Tab key does not
  move the focus into it, and one that is hidden lets go of the focus, so a field in it ends its
  edit. Nor does it get keys nobody took or files dropped where nobody under the pointer took them,
  or open a modal, and its `needs_draw` and `next_draw_deadline` no longer keep the app drawing. It
  is still laid out, at no size, and hears events for every widget, such as `WindowDeactivated`. In
  the view's `children()` a wrapper now stands around it: `as_any` is the sidebar's, `id` and
  `type_name` are the wrapper's.
- A `TabView`'s page that goes because the app wrote another tab to the shared cell lets go of the
  focus, the hover and a press at the next layout. A field in it ends its edit (`on_edit_complete`),
  where its text was lost to an app that saves there and the next keys went to the field in its place
  on the new page. A button does not stay hovered or pressed and does not click, and a slider's drag
  ends with one `on_release`.
- A widget hidden under the pointer gets `MouseLeave` and lets go of its hover as it is hidden, not
  only when the mouse moves next, and shows no tooltip any more. Until that move no widget is the
  first under the mouse (`App::first_under_mouse`, `UnderMouseState::FirstUnderMouse`).
- A `ScrollView` hidden while a finger pans it, or while it still moves from a flick, stops where it
  is. Every later tap where it had been was lost.
- A widget that hides itself when it is pressed no longer lets the release click what was under it.
- When the window loses the pointer in the middle of a press (`MouseCaptureLost`), as when another
  window takes over, these end it too: the color pickers, `Scene`, `TreeView`, `RichTextEdit`, the
  Markdown editor, a `TabView`'s divider, the inspector's divider, `ToggleSwitch`, `Button`,
  `Clickable`, `RadioButton`, `SegmentedControl`, `AnchorPicker` and widgets in menu rows. They went
  on following the mouse, or looked pressed.
- A press on the tab a `TabView` shows is no longer lost when the app wrote another tab to the shared
  cell since the last layout.
- A `TextArea`'s caret among spaces hidden where a line wraps is drawn on the line they follow. It
  was drawn on the last line of the whole text, and the view scrolled there: typing a space at the
  end of a paragraph whose last line was exactly full was enough.
- A `TextArea` whose caret or selection an app put inside a character of several bytes no longer
  panics on the next edit, move, copy or composition.
- A `TextField` whose text got shorter (keys, undo, `set_text`) while the mouse still held a
  double-clicked word no longer panics on the next edit after the mouse moves.
- Narrowing a `Table`'s column while scrolled to the right end keeps its edge at the pointer. The
  column went on shrinking with every mouse move, even while the pointer stayed where it was.
- Dragging a `Table`'s column edge ends when the window loses the pointer, as when another window
  takes over in the middle of it. The edge went on following the pointer with no button down.
- A `ScrollView` with a `Solid` bar comes to rest around content that is taller where it is wider,
  as a picture scaled to its row is. Where such content overflowed at the full width but fitted
  beside the bar, the bar came and went with every layout. Now the bar stays there, with a thumb as
  long as its track, and the content is laid out beside it.

## [0.10.0] - 2026-12-26

### Breaking

- `TextSuggestion` has a new public field, `caret_offset: Option<usize>`. Code that builds one
  with a struct literal must add `caret_offset: None` (or build it with `TextSuggestion::new`
  and the `with_*` builders, which set it).
- `WidgetBase` has two new public fields, `access_name` and `access_stamp`. Code that names every
  field in a struct literal builds it with `WidgetBase::new()` instead, or adds
  `..WidgetBase::default()`.

### Added

- `TableBuilder::keyboard` gives a `Table` keyboard control, with a `TableKeyboard`: Up, Down, Page
  Up, Page Down, Home and End move the current row, Shift asks to extend the selection to it, and
  Enter activates it. The app keeps the current row and hears of a move as a `RowMove`. The table
  then takes focus from Tab, a press on a row or `request_focus`, scrolls as little as shows the
  row, and outlines it while it has focus. A press on its header or scroll bars does not take that
  focus away. An app that builds the table anew for each current row must share its
  `scroll_offset_cell`. `TableKeyboard::reveal_cell` lets the app ask for the current row to be
  scrolled into view after it moved the row itself. A `rows_provider` is also asked for the rows
  before a key moves over them, so keys pressed between two layouts see what the last one changed.
  Without `keyboard` a table takes no focus and ignores keys, as before.

- `agg_gui::grid`: where rows and columns are, for `Table` and for grids an app paints itself. It
  is arithmetic only, with no widget, data or drawing. `LineSizes` describes the rows or columns
  (`UniformLines` and `[f64]` are ready-made; implement it for a sparse index), and `lines_in`
  walks the ones in view. `GridView` places cells for one frame with headers, frozen rows and
  columns, scroll, zoom and edges on whole device pixels, says what is in view and under a point,
  and gives the least scroll that shows a range. `move_cell` moves a cell cursor for the arrows, Page
  Up/Down, Home and End. Zero-size (hidden) lines are passed over throughout.

- `agg_gui::access` describes the widget tree to screen readers in agg-gui's own types, for a shell
  to map to the platform. A widget describes itself with `Widget::access_node` and does what it is
  asked in `Widget::perform_access_action`; both have defaults, so existing widgets compile
  unchanged. `with_access_name` (from `AccessExt`, stored in the new `WidgetBase::access_name`)
  names any widget from app code. `AccessTree`, which the shell owns, returns the nodes that changed
  since the last update, keeps their ids across rebuilds, and performs an action on the live widget.
  A control that may be another one after a rebuild (a row's "Delete" button among others alike)
  gets a new id instead, and is not acted on until the client has heard of it. `Label`, `Button`,
  `Clickable`, `Checkbox`, `ToggleSwitch`, `RadioButton`, `RadioGroup`, `Slider`, `Hyperlink`,
  `ProgressBar`, `Window` (with its collapse, maximize and close buttons) and `ModalSheet` describe
  themselves and act as they do for the mouse and keyboard. A switch, slider, radio group, progress
  bar or sheet shows no name of its own: give it one with `with_access_name`. Any other focusable
  widget is reported as an unknown control.
- Screen readers can also read and operate menus, combo boxes, trees and lists. `MenuBar`, the text
  widgets' and Markdown's right-click menus, `ComboBox`, `TreeView` and `ReorderList` need no change
  in an app, except that a combo box, tree or list needs a name (`with_access_name`). While a menu
  or a combo box's list is open, its highlighted row is what has the focus for a screen reader. A
  click on a tree row is one click of the mouse; Enter activates the row.
  - A widget that hosts its own `PopupMenu` hands the rows on with `PopupMenu::host_access_node`
    and `PopupMenu::perform_access_action`; one that hosts a `TextContextMenu` has the same two
    steps there. A widget that wraps one of these widgets and forwards calls by hand forwards
    `access_node` and `perform_access_action` too.
  - For widgets of your own there are the roles, states and actions these use (`AccessRole::Menu`,
    `ListBox`, `Tree`, ...; `expanded`, `selected`, `position`; `AccessAction::Expand`, ...).

- `Label::with_break_long_words(true)` shows a word too wide for a wrapped label whole, such as a
  long path, command or address: it is broken between characters over as many lines as it needs,
  where it was cut off at the label's edge. Lines still break at spaces first. It also keeps the
  spaces inside a line as they were written. Off by default.

- `Label::with_left_to_right(true)` draws every line in the order its characters are written, for
  commands, paths and addresses: a line whose first letter is Hebrew or Arabic ran right to left as
  a whole, its Latin words and digits backwards. `MarkdownView::with_left_to_right_code(true)` does
  the same for code blocks and inline code. Both are off by default. `TextShapeHints::left_to_right`
  is the same for text an app draws itself with `DrawCtx::fill_text_with`.

- `MarkdownView::with_break_long_words(true)` shows a word too wide for a row whole, over as many
  rows as it needs, where it was cut off at the view's edge. A link or an inline code span keeps its
  look and its click area on every row, and is selected and copied as the one word it is. Off by
  default.

- `MarkdownView::with_html_as_text(true)` shows HTML the view does not draw as the text it was
  written as. Without it, the default, an HTML block such as `<div>…</div>` or `<details>` shows
  nothing, the text in it included, and a tag inside a line is left out.

- A `ComboBox` list too long to show whole fades at each end that has more rows past it, as a
  `ScrollView` does, while scroll bars are `ScrollBarVisibility::AlwaysVisible` and three or more
  rows show. The selected and highlighted rows stay at full strength. The installed
  `ScrollBarStyle`'s `fade_size` and `fade_strength` set it; a strength of 0 turns it off.
- A host can load a Markdown picture only once the user has clicked it. `MarkdownView::image_at_point`
  and `RichMarkdownEditWidget::image_at` name the picture under a point, and `reload_image` on each
  asks the loader again for one it refused, leaving the others, the document and its undo history
  alone. The rich editor's loader now also serves the pictures in its rendered Raw blocks (a quote
  inside a quote), which went to the thread's or the process default whatever loader the editor was
  given, and a picture arriving there makes room for itself. `set_link_placeholder_icon` gives the
  rich editor the icon a view already shows until a picture loads.

- A picture loader that passes its loads on to another can hear how each came out.
  `RemoteImageDone::on_finished` tells it the picture, a `LoadedImage`, or that the load failed, and
  `RemoteImageDone::deliver_loaded` answers a later load with that picture, so several views, or one
  built again, share one request.

- `Window::with_keeps_focus_on_press(true)` makes a press on the window's title bar, on the buttons
  there, on a resize edge or on a bare place in its content leave keyboard focus where it was, for
  a tool window the user moves while typing somewhere else. Off by default: such a press clears
  focus, as before.

- `TableBuilder::row_bands` paints alternating rounded rows and can
  extend that pattern through unused space without adding interactive rows.

- `TextSuggestion::with_caret_offset(usize)` leaves the caret inside the accepted text instead
  of after it: a byte offset into `insert_text`, as a snippet's `$0` puts it. `TextArea` and
  `TextField` both honour it. They move it back to a character boundary, carry it through what
  they do to the insert (line ends become `'\n'`, a field's char filter), and keep it inside the
  inserted text. The accept stays one undo step, and redo puts the caret back at the offset.

- `TextArea::with_text_suggestions(TextSuggestionController)` and `TextArea::text_suggestions`
  give the multi-line editor the caret suggestion list `TextField` has, for completions or
  snippets. A typed character asks the provider. While the list is open, any other edit asks
  again. Ctrl+Space asks on demand. Tab accepts the highlighted row. The accept replaces the
  typed word with the row's `insert_text`, which may span lines, as one undo step. Escape closes
  the list. Up and Down move the highlight, or close the list and move the caret when it has a
  single row. Moving the caret, clicking, scrolling, losing focus, an input-method composition
  and turning read-only all close it. It never opens over a selection or in a read-only area.
  Text input (a soft keyboard's characters, an input-method commit) asks the provider as a
  typed character does. `set_text` and `set_text_as_undo_baseline` close the list, and a list
  whose text or caret changed through the shared `TextEditState` since it was asked closes
  instead of accepting, so Tab then indents. The provider reads the area's buffer in place,
  borrowed for the call: a keystroke costs the same with a controller attached as without, at
  any document size. A provider must not write the area's `TextEditState` while it runs.
- `TextSuggestionController::with_accept_on_enter(false)` makes Enter close the list and reach
  the editor (a new line in a `TextArea`, the submit in a `TextField`), leaving accepting to Tab.
  The default (`true`) keeps Enter accepting. `accepts_on_enter` reads the setting.
- `RichMarkdownEditor::with_text_suggestions(TextSuggestionController)` and
  `RichMarkdownEditWidget::with_text_suggestions` / `set_text_suggestions` /
  `text_suggestions` give the rich Markdown editor the same caret suggestion list, with the
  same keys: the list takes Tab before list indent, table cell moves and code indent. The
  provider gets the plain text of the caret's block (a table cell's text; a code block's caret
  line), no markdown punctuation, a hard break as `'\n'` and any other inline atom as
  `SUGGESTION_ATOM_CHAR` (U+FFFC), with byte offsets into that text. An accept replaces the
  typed word as one undo step, through the edit pipeline. The insert keeps the word's style, is
  literal text, and dirties only the caret's block, so every other block keeps its source
  bytes. An insert of several lines goes in as Paste puts plain lines in. In a code block it is
  literal. The rich editor has no read-only mode, so a host showing a document it must not
  change attaches no controller. Text input opens the list as typing does; `set_markdown` and
  `set_document` close it, and a list whose document or caret changed through the editor's
  state since it was asked closes instead of accepting.
- `RichEditorState::document_changes` counts the document's changes (each raise of the
  document-changed handlers).

- `DrawCtx::fill_disjoint_circles` fills a batch of separate, equal-radius
  circles. The default implementation uses a single compound path.

- `ToggleSwitch::with_animation_fps` paces the slide and press ring at a live
  frame rate. Returning zero applies changes immediately.

- `WeightedWrapRow` balances fixed-height cells over multiple lines and
  shares each line by weight as the available width changes.

- `Window::with_visibility_fps` paces open and close fades on retained and
  software renderers. Returning zero applies visibility changes immediately.

- The path editor's input routing is shared: `EditorHost` (press, motion, release, draft input,
  commands) and `EditorCommand` let an app put its own document, undo and painting behind
  `SvgEditor::with_host`, while `SvgEditor::dispatch` keeps the keys and gestures the same in
  every host. `SvgEditor::new` still builds the self-contained editor.
- Path editor: click a shape, by its fill or an edge, to select all of its points, holes
  included. Dragging any selected point, edge, or the fill of a shape that is selected whole moves
  the whole selection as one undo step. Every curve stays the kind it was, except that a drag with
  a mirror guide on turns quadratic curves into cubic ones of the same shape. With a guide on, what
  the mouse has hold of follows it, its image mirrors that, and every shape that is selected whole
  keeps its form: one that is its own image slides along the guide. An edge outside the selection
  drags on its own. A drag from a fill that is not selected, or from empty canvas, draws a box.
  With Shift a box adds and a click toggles the point or the shape; with Alt a box takes points
  out. Ctrl+Alt-drag zooms. Escape or a lost mouse puts back both the path and the selection. The
  canvas rings the points a box is about to select, and the line under it names these gestures.
- `svg_editor::Gesture` and `GestureHost`: those rules for any editor. A host keeps a `Gesture`,
  passes it the press, moves, release, Escape (`call_off`) and lost capture, and answers for its
  own points (named by any `Copy + Ord` type), selection, hit testing and drags. `Gesture::take`
  takes it out of the host for a call; a debug build panics if the host asks it anything
  meanwhile. `Band` is the rubber band to paint. `EditorHost` is unchanged, so a host takes them up when it wants to.
- Path editor: double-click an edge to split it there (mirrored copies split too), and keep the
  button down to put the new point where it belongs; a ring shows where a double-click would split.
  `hit_shape` and `ShapeHit` give the same picking to a host.
- `svg_editor::shape_contours(contours, contour)` gives the contours that make up one shape: the
  filled outline a contour belongs to, then the holes directly in it. An island in a hole, a
  contour that only crosses the outline, an open contour and one with a coordinate that is not
  finite are shapes of their own. Pass it `ShapeHit::Body`'s contour to act on everything a click
  on a fill should take.
  `svg_editor::shapes(contours)` lists every shape of a path. Both work out the whole path's
  nesting, so call them on a press rather than on every mouse move.
- Path editor: **Fit curves** replaces runs of three or more selected samples (or the whole
  drawing) with cubic curves within half a screen pixel, keeping existing curves and corners
  (`Path::fit_curves`). It is refused, with a message, while mirroring is on.
- `SvgEditor::set_grid`: a point drag snaps to a grid in SVG units.
- `MAX_DECODED_IMAGE_BYTES` (512 MiB natively, 256 MiB on wasm32) and `fits_decode_budget(width,
  height)`, in the new `image_budget` module: the most RGBA one decoded picture may take.
- `MAX_ANIMATION_BYTES` (128 MiB natively, 64 MiB on wasm32), in `image_budget`: the most RGBA
  all of one animated GIF's frames may take together. Its frames stay in memory while it plays,
  so it is smaller than the single-picture budget.

- `TextArea::with_line_clipboard_when_empty(bool)` and `line_clipboard_when_empty()`: VS Code's
  empty-selection clipboard. With nothing selected, Copy (Ctrl+C / Cmd+C or the right-click menu,
  which then enables Copy, and Cut while editable, without a selection) copies the caret's logical
  line with its `"\n"` or `"\r\n"` ending (the last line gets a `"\n"` added); Cut copies it and
  removes the line as one undo step (the last line takes the line ending before it, so no empty
  line is left; the caret lands on the line taking its place at the same column, clamped); and
  Paste of a line copied or cut that way, while the clipboard still holds exactly that text,
  inserts it as a whole line above the caret's line, the caret keeping its place in its own line.
  A read-only area copies the line but refuses Cut and Paste. Off by default, so a `TextArea`
  behaves as before unless it opts in.

- `RichEditorState::line_clipboard_when_empty` (a public field, `false` by default): the same for
  the rich Markdown editor (`RichMarkdownEditor` / `RichMarkdownEditWidget`), where the unit is the
  caret's block (paragraph, heading, list item, quote paragraph, table or Raw block) and, in a code
  block, the caret's code line. A block copy keeps its kind and styles (plain text plus styled
  HTML, as a selection copy of the whole block would); Cut removes the block; Paste puts it in as a
  block of its own above the caret's block. `paste_insert::insert_blocks_before` (crate-internal)
  does that insertion.

- `clipboard::set_line_text`, `clipboard::set_line_rich_text` and `clipboard::is_line_copy`: the
  thread-local "last line copy" marker behind both. Every other clipboard write (`set_text`,
  `set_rich_text`, `set_image_rgba`) forgets it, `simulate()` starts without one, and
  `is_line_copy` also compares the text (line endings aside), so a copy made in another program, or
  pasted back through the browser's `paste` event or a Paste button's asynchronous read, counts as
  the line copy only while it is the same text.

### Changed

- A `MarkdownView` with nothing to load pictures with (no provider, and no loader of its own, its
  thread's or the process's) copies a picture in the selected text as its description instead of
  its address, and leaves out HTML it does not draw, so what the copy is pasted into loads nothing
  the view did not. The picture's right-click menu still copies its address when asked to: "Copy
  Image URL", and "Copy Image" of a picture that is not loaded. A view that loads pictures copies as
  before. A loader that refuses every picture counts as none when it says so with the new
  `RemoteImageLoader::loads_pictures`, which answers `true` unless overridden.

### Fixed

- The right-click menu of a `MarkdownView` works by key: Up and Down move the highlight, Enter or
  Space picks the highlighted row and Escape closes the menu. It passed over every key while it was
  open. The view's Copy and Select All shortcuts now close it too.
- A vertical `MenuBar` puts its titles at the top of its own bounds. It placed them from the height
  its parent offered, so under a parent that offered more than the titles need and then gave the bar
  only what it asked for (`Named`, `Padding`, `Conditional`), they were neither painted nor
  clickable.

- A `ComboBox` whose `with_options_cell` list is replaced while it is open no longer reports the
  picked row's index into the new list, where it means another option. A click or Enter on an old
  row closes the list without calling `on_change`.
- `Table` reports clicks and hover for the row and column painted under the pointer. The line
  between two rows belongs to the row below it (it went to the row above), and the bottom edge of
  the last row and the right edge of the last column are outside (the right edge reported column
  0). A table with no columns reports no clicks. Rows of zero height are never painted; uniform
  ones all were, however many.
- Moving the pointer over or clicking in a `Table` of uniform rows takes the same time however many
  rows it has.

- `MarkdownView::on_link_click` is called only for a click on the link: the button goes down on it
  and comes up on the same one. It was called for any release on a link, also when the press was
  below or beside the text, or on words that became a link meanwhile. A double click on a link calls
  it once, not twice. Fast clicks on several links, or on one whose text or address changes with
  each click, still call it for each.

- `MarkdownTableCell::links` has one entry for each link. A link with several styles could be listed
  more than once, and two links to one address with nothing between them were listed once.

- A mark the font lacks (an enclosing keycap, a Cyrillic number sign) is drawn from the fallback
  font, or as the missing glyph, where the letter before it was drawn a second time. So is every
  person of an emoji sequence and the skin tone after a hand, where the first was repeated, and a
  Thai or Lao AM is drawn once.

- A wrapped `Label` whose text was set while it was laid out with no width drew its old text when it
  had its width back.

- Enter follows a focused `Hyperlink`, which Tab could reach but no key could activate. Space does
  not, as in browsers.

- A draw scheduled with `animation::request_draw_after` is no longer lost when an earlier
  deadline is due or comes due in the same frame. The later request was folded into the earlier
  one and `App::paint` dropped both, so a reactive window whose timer was re-armed from a shell's
  `on_frame` could stop painting until the next input. A request made while the pending deadline
  is already due now keeps its own time. `animation::begin_frame()` (new) marks where a frame
  starts: the paint that follows serves only the deadlines due at that moment. agg-gui-shell,
  agg-gui-web-shell and `LayoutTracker::tick` call it; an app with a frame loop of its own should
  call it once per painted frame, before its per-frame work and `App::layout`.
- A finger that lands while a frame is slow is no longer taken for a long press when the page
  runs another frame before it handles the landing. A browser passes on the finger's next move
  or its lift only after the page has handled the landing, so a quick tap on a button or a drag
  on a 3D view handled late used to become a right click and do nothing. The frame poll now
  waits for a whole frame that began after the landing was handled.

- Path editor: `hit_shape` reports a body exactly where the even-odd fill paints, and its contour
  is the outline of a shape that fills the point: the one `shape_contours` starts with. It used to
  depend on the order the contours were stored in, so a click on an island in a hole could answer
  with the outline around both. Where shapes cross, it is the shape with the smallest outline
  among those that fill the point. It also passes over the parts of a path that are out of reach,
  so a mouse move over a large traced path costs far less. Edge hits are unchanged.
- Path editor: dragging or deleting a fill takes the holes in it along, as one undo step, and a
  picked fill shows the curve handles of its holes too, ready to drag. Only the outline moved,
  went or showed its handles before.
- `SvgEditor` keeps the keyboard when the app builds the tree around it again. It had no
  `WidgetBase`, so focus knew it only by its address: when the allocator gave that address to
  another widget of the new tree, the keyboard went to that widget, or to none. It now answers
  `widget_base` with its host's, or with one of its own when the host has none, so a tooltip set
  on it also shows.

- Empty nested clips in the software renderer no longer leave thin strokes
  outside a scroll view.

- A GIF could decode into far more memory than its file size: the `image` crate's GIF decoder
  sets no limits, and composites every frame onto the whole logical screen, so a 35-byte GIF
  claiming a 12000×12000 screen decoded to 576 MB (a 65535×65535 one overflowed on wasm32), and
  a 300-frame 1920×1080 screen recording to about 2.5 GB. `ImageSequence::load_gif` (the
  markdown views' animated GIFs) now refuses a screen over `MAX_DECODED_IMAGE_BYTES` before
  decoding anything and keeps only the frames that fit `MAX_ANIMATION_BYTES` together (that
  screen recording keeps 16 frames, 127 MiB; 8 frames, 63 MiB, on wasm32), keeping the first
  frame even when it alone is over the animation budget, so such a GIF still shows; a truncated
  GIF keeps the frames before the damage. `decode_image_bytes` decodes only a GIF's first frame,
  the one it returns, and holds every raster decoder to the budget.
- `decode_image_bytes` and the markdown views' remote images checked the `image` crate's
  allocation limit in the file's own colour type and then widened the picture to RGBA, so a
  22000×22000 grey PNG of under a megabyte became 1.9 GB. A picture's size is now read from its
  header first and counted at four bytes a pixel against `MAX_DECODED_IMAGE_BYTES`; one over it
  is refused before anything is decoded. An SVG whose declared size is over the budget is drawn
  smaller, keeping its shape, instead of allocating a framebuffer of that size.

## [0.9.0] - 2026-12-12

### Breaking

- `TextAreaScrollInfo::source_line_rows` (a `Vec<usize>` field rebuilt or spliced on
  every re-wrap) is gone. A scroll watch now answers row queries from the area's line index, in
  logarithmic time and without a copy: `first_row_of_line(line)` (the row source line `line`'s
  number sits on; the row count past the last line), `line_of_row(row)`, `line_count()` and
  `row_count()`. Migration: replace `info.source_line_rows[i]` with `info.first_row_of_line(i)`
  and `info.source_line_rows.len()` with `info.line_count()`; a gutter that binary-searched the
  vector for the lines in view searches `0..info.line_count()` through `first_row_of_line`
  instead (the Code Editor demo's `visible_gutter_lines` shows how).
- Scroll bars are visible by default: `ScrollBarVisibility::default()` and the global
  `current_scroll_visibility()` are `AlwaysVisible` (they were `VisibleWhenNeeded`), so every
  `ScrollView`, `TextArea`, `RichTextEdit`, Markdown editor and combo-box popup whose content
  overflows paints its bar at its full `bar_width` and opacity without hovering (see Changed below
  for the details and the darker resting thumb). Migration: an app that wants the old auto-hiding bars calls
  `set_scroll_visibility(ScrollBarVisibility::VisibleWhenNeeded)` once at start, or builds one
  view with `ScrollView::with_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)`.
- Behaviour changes with their own migration lines under Changed below: an edit made to a bound
  `TextEditState` from outside a `TextArea` is now an undo step (call `clear_undo_history` after
  loading text that should not be undoable), and Ctrl+Tab / Ctrl+Shift+Tab reach the app's global
  key handler first (a handler that answers `true` for every key now swallows them).

### Added

- `DrawCtx::fill_text_with(text, x, y, &TextShapeHints)` and
  `DrawCtx::measure_text_with(text, &TextShapeHints)`: draw and measure a piece of a longer text
  under the script and direction of the whole, so a piece that starts in another script (a window
  of a long line starting in Greek, Cyrillic, CJK or Korean, or in no letter at all) keeps the
  contextual forms and widths it has in the whole, such as a code font's `->` ligature.
  `TextShapeHints { script, direction }` (with `TextScript`, an ISO 15924 tag, and
  `TextDirection`) leaves a field it does not set to the text; `TextShapeHints::of_text(whole)`
  gives the hints a shaping of all of a text takes for itself. Both methods have default
  implementations that ignore the hints and call `fill_text` / `measure_text`, so existing
  `DrawCtx` implementations compile and behave as before; `GfxCtx`, `LcdGfxCtx` and the wgpu
  renderer honour them. `fill_text` and `measure_text` are unchanged. The matching free functions
  are `measure_advance_with`, `measure_text_metrics_with`, `shape_glyphs_with`,
  `with_shaped_glyphs_with`, `lcd_coverage::rasterize_text_lcd_cached_with` and
  `lcd_coverage::rasterize_text_gray_cached_at_phase_with`; with default hints each gives what its
  unhinted counterpart gives. `TextArea` shapes every window it measures of a long row, every cut
  of it it paints and every window of a long line it re-wraps from an edit under the script and
  direction of the whole row or line, so their carets, pens and rows are those of the whole.

- `reserve_text_headroom(&mut String)`: give a buffer an app builds itself the room a `TextArea`
  keeps past its text for edits (an eighth of its length, at most 16 MB), so the first insert into
  a large file does not double it. Text set through the area (`with_text`, `set_text`,
  `set_text_as_undo_baseline`) and the undo history's copy of it get that room already.
  `text_with_headroom(&str)` makes such a buffer as a copy of a text an app keeps (one copy, no
  reallocation).

- `Widget::text_input_revision()` (default `None`) and `TextRevision`: a cheap stand-in for a text
  widget's committed text, the shared `TextEditState` and its content epoch. `App` remembers the
  focused widget's text after every key, text input, press, release and drag (so a rebuilt widget
  showing the same text keeps the caret and selection); it now remembers a revision where the widget
  gives one instead of copying the text, which cost a copy of the whole buffer per keystroke in a
  large file. `TextArea` gives one while no input-method composition is shown. A custom widget on a
  shared buffer can return `TextRevision::new(buffer)`.

- `claim_web_key(key)` / `release_web_key` / `is_web_key_claimed`: claim a key pressed without
  Ctrl/Cmd (with or without Shift, never with Alt) from the browser, so the web keyboard bridge
  `preventDefault()`s it after forwarding it to the app. For F-keys an app binds itself, such as
  F3 / Shift+F3 for its own find next / previous, which the browser otherwise takes to open or
  step its page search. F1 stays claimed for every app.

- `StatefulHighlighter::next_state(line, &state_in)`: the state a line leaves without its spans,
  provided (it calls `highlight_line` and drops the spans, so existing highlighters are unchanged).
  The area calls it for the lines it walks past without painting them, such as every line above
  the view on a jump to the end of a long file, and `highlight_line` only for the painted lines. A
  highlighter that can find the state without making spans (no keyword lookups, colours or
  allocations) overrides it; it must return the state `highlight_line` returns.

- `StatefulHighlighter` and `TextArea::with_stateful_highlighter(h)`: a syntax highlighter that
  carries state from one source line to the next, so block comments, raw and triple-quoted strings
  and fenced code colour every line they cover. `highlight_line(line, &state_in)` returns the
  line's `HighlightSpan`s (`(start, end, color)`, relative to the line) and the state the next line
  starts in; `State` is `Clone + PartialEq + Default`. It is called once per source line (text
  between `'\n'`s, not per wrapped row), and the area caches each line's spans and entry and exit
  state: an edit re-highlights from its first changed line and stops as soon as a line is entered
  with the state it was cached with, and lines are highlighted only down to the last painted row
  (plus a few), so opening a large file highlights what is shown and a keystroke that changes no
  state highlights one line. Rows recoloured below an edit (typing `/*`) repaint in the same frame.
  The highlighter must be a pure function of the line and the state: the cache is dropped when the
  visuals change (spans carry resolved colours) and when its `revision()` changes, so bump that for
  any other outside input. `with_highlighter` closures are unchanged (called per wrapped row at
  paint, uncached, so they may still read outside state); installing either kind replaces the
  other. The demo's Code Editor colours nested `/* … */` comments across lines with it.

- `TextAreaHistory` and `TextArea::with_history(handle)`: a shared, cloneable handle that keeps a
  `TextArea`'s undo / redo history and scroll position outside the widget, so an app that rebuilds
  its editor (switching tabs) continues the same undo stack and returns to the same place in the
  text. `TextAreaHistory::new(edit_state)` binds the handle to one `TextEditState`, and
  `with_history` makes the area edit that state; build every area for the buffer with a clone of
  the same handle (two areas shown at once on one handle share the steps, but the scroll place is
  whichever moved last). The scroll place is the source position of the first visible row plus the
  fraction of that row scrolled past, so a rebuild at another font size or width shows the same
  text on top; it is restored once, at the first layout given a non-empty size, clamped to the
  text then (vertically to the last row, sideways to the widest unwrapped line). `clear()` forgets
  the steps for text replaced from outside that undo must not reach back past (a reload from
  disk); `record_outside_change()` makes a write into the buffer an undo step at once (an app
  command that writes the buffer, run several times, then undoes one run at a time);
  `can_undo`, `can_redo`, `step_count`, `redo_step_count`, `memory_bytes` and `edit_state` read
  it back, and
  `TextArea::history()` returns an area's handle. `with_edit_state` still starts a fresh history,
  except on a handle for that same state, whose steps it keeps whichever builder comes first;
  text from `with_text` goes into the handle's buffer whichever comes first.
- `TextAreaHistory::with_byte_budget` / `set_byte_budget`, `DEFAULT_UNDO_BYTE_BUDGET` (8 MiB),
  `MAX_UNDO_STEPS` (200) and `MIN_UNDO_STEPS` (10): a `TextArea`'s undo steps share their text
  snapshots (`Rc<str>`, one copy per step instead of two). Past the byte budget the steps furthest
  from the text shown are dropped first, redo steps from the far end, then the oldest undo steps,
  never below `MIN_UNDO_STEPS`.
- `TextArea::with_read_only(bool)`, `set_read_only` and `is_read_only`: a read-only area shows
  text the user can select, copy and scroll but not change. Unlike `with_enabled(false)` it takes
  focus and keeps its caret; caret navigation, Select All, Copy, the wheel and the scroll bar work.
  Typing, Enter, Backspace, Delete, Cut, Paste, Undo, Redo, input-method commits and compositions,
  and the on-screen keyboard's word replacement are refused; the right-click menu and the touch
  toolbar offer Copy and Select All only, and the area asks for no on-screen keyboard
  (`accepts_text_input` is false). Tab and Shift+Tab are left to focus traversal instead of
  indenting. Typed characters, Space included, are left to the app; a read-only `TextField`
  consumes Space instead. The key intercept still runs but may not change the text: a change it
  makes is reverted after it returns, even one it did not announce with `note_text_change`, so an
  app that loads or replaces a read-only area's text does it outside the callback. `undo`, `redo`, `can_undo` and `can_redo` do nothing / answer
  `false` while read-only. Text the program sets (`set_text`, a bound `TextEditState`) is not
  affected.
- `claim_web_key_chord(key)`, `release_web_key_chord` and `is_web_key_chord_claimed`: the web
  keyboard bridge cancels the browser's default for Ctrl/Cmd+`key` (with or without Shift, never
  Alt) on a named key the app claims, as `claim_web_shortcut` does for characters. Ctrl/Cmd+PageUp
  / PageDown, for an app that switches its own tabs with them, are the reason. A browser that
  reserves a chord for itself ignores the cancel and still switches its own tabs.
- `focus::request_focus_traversal(forward)` moves keyboard focus to the next or previous focusable
  widget, as Tab / Shift+Tab do, at the next layout: for an app key that cycles focus between
  areas (F6) from a key handler, which cannot reach the `App`.
- `DocumentTabs`, a stock strip of closable, drag-reorderable document tabs for editors (one tab
  per open file). It is model-agnostic: the app passes a closure returning its tabs
  (`DocumentTab`: a stable id, title, tooltip and the flags active, dirty, preview and missing),
  read every layout and paint, and a handler that receives `DocumentTabsEvent`s (`Activate`,
  `Close`, `Pin` on a double click, `Reorder { from, to, id }`, `New` from the + button, and
  `MenuAction` from the context menu whose entries the app supplies through
  `with_context_menu`). Each event carries its tab's id with its index, and one whose index no
  longer holds that id when it is sent (the tabs changed since the last layout) is dropped. Titles elide to fit 90–240 px tabs; unsaved tabs show a dot that turns
  into × on hover; preview tabs are faux italic, missing files struck through. A tab dragged
  past the threshold slides its neighbours aside, scrolls the strip at its edges, and Escape
  cancels; Ctrl+Shift+PageUp / PageDown (Cmd on macOS) moves the active tab when the focused
  widget leaves those keys alone. `document_surface(&Visuals)` is the colour the active tab
  shares with the document below it. Shown in the demo's Misc Demos window.
- `decode_image_bytes(bytes)` decodes a picture file (PNG, JPEG, GIF, WebP, BMP, ICO, SVG) the
  way a remote image loader's bytes are decoded, into a `DecodedImage` (RGBA8 pixels, size and
  the pixel density the file declares). A host that keeps decoded pictures itself serves them
  to views through `MarkdownView::with_image_provider` or the rich editor's
  `set_image_provider`, so a view built again has them at its first layout.
- `fetch_bytes(url, on_done)` and `FetchResult`, the GET behind `HttpRemoteImageLoader`, are
  public, for a host that fetches bytes it keeps rather than handing them straight to a view.

- `detect_system_theme()` reads the operating system's light / dark setting (the browser's
  `prefers-color-scheme` on wasm32) and answers `ThemePreference::Dark` or `Light`. It takes about
  20 µs on Windows; an app on `System` that polls it every couple of seconds from a frame hook, to
  follow the user switching the OS theme while it runs, calls `system_theme_cached()` (below). It comes from the `dark-light` crate behind
  the new `system-theme` feature, on by default; without the feature the answer is always Dark.
  Apps that copied the demo's `detect_system_theme` can call this one instead.
- `system_theme_cached()` is `detect_system_theme()` for polling from a UI thread. On Linux and the
  BSDs a reading opens a D-Bus connection to the freedesktop portal (or spawns `dconf`), which can
  block for milliseconds or longer; `system_theme_cached()` answers from the last reading and
  starts a fresh one on a background thread at most every `SYSTEM_THEME_REFRESH` (2 s), so the
  caller never waits after the first call (which reads directly, so the first frame is right). It
  does the same on Windows; on macOS (AppKit's appearance belongs to the main thread) and wasm32
  it reads directly.
- `ThemePreference::resolve()` turns a preference into the theme it stands for now: `Dark` and
  `Light` are themselves, `System` asks `detect_system_theme()`. It never returns `System`.
- A `stock_icons` module of vector icons for symbols Font Awesome 4.7 lacks, starting with
  `paint_panel_left_icon(ctx, rect, color)`: the "panel left" sidebar toggle (a rounded box with a
  divider a third of the way in, as in VS Code). It fills `rect` in `color` with one-logical-pixel
  lines on whole device pixels, so it is crisp at any scale. Show it on an icon-only `Button` with
  `with_icon_painter(|ctx, size, color| paint_panel_left_icon(ctx, rect_in(size), color))`; the
  painter gets the button's text colour, so the icon follows the theme like a glyph label.
- `Widget::backbuffer_band_clip_y()`, a default method (`None`), lets a widget on the over-scan
  band (`backbuffer_band`) name the widget-local rows `(lo, hi)` its band blit may show. The
  framework clips the blit to them as well as to the bounds, rounded out to whole physical rows
  as a raster's own clip rounds a clip edge. It is for a band widget with a transparent
  background, which cannot paint over band rows that must not show (a frameless `TextArea`'s
  padding). Nothing changes for a widget that does not override it.

- `TextAreaHistory::revision()`: a number naming the buffer's text at its place in the undo
  history. Undo and redo bring back the revision the text had there; every other change of the
  text (an edit, typing that grows the newest step, an outside change once recorded, text set
  without a step, `clear`) makes a new one that no history has handed out before. Caret moves keep
  it. `None` while the buffer holds a write from outside the area not yet recorded, or an input
  method's composition. An app keeps the revision of the text it saved, and knows the text is that
  text again whenever the revision is (undoing back to the save) without a copy of the text to
  compare against.

- `text_buffer_capacity(len)`: the capacity a `TextArea` gives a buffer of `len` bytes (an eighth
  more, at most 16 MB of room), for an app that reads a file straight into a buffer of that size,
  so `reserve_text_headroom` finds the room there already.

- `TextAreaHistory::line_count()` and `TextAreaHistory::caret_line_col()`: how many source lines
  the buffer has, and the caret's line and column (from 0; the column counts `char`s). They read
  the line index the area on the handle already keeps for its word wrap, by binary search, and
  keep each answer until the text or the caret moves, so a status bar or line-number gutter can
  ask every frame of a 100 MB file. Without an area, or after a write from outside before the
  area's next layout, they count newlines instead.

### Changed

- Moving focus to a text widget no longer copies its whole text unless the on-screen keyboard is
  on (`on_screen_keyboard::set_enabled`): the copy only feeds the keyboard's sentence-start
  capitalisation, and focusing a 100 MB editor copied it whole at its first layout and on every
  tab switch.

- `TextArea::measure_min_height` (the height an ancestor `Window`'s tight fit asks for) no longer
  wraps a text of more than 64 KB whole: it counts the rows the area already wrapped at that width
  for that text, and otherwise counts each line as the lazy wrap takes it (wrapped where that
  shapes nothing, estimated elsewhere). Shorter texts are counted exactly, as before.

- `TextArea` wraps only what is seen. Opening a text, a new width or font, and a paste of more than
  64 KB wrap a line now only when that is cheap and exact (it surely fits, or the font's
  one-advance fast path measures it: ASCII in a monospaced code font); every other line, which
  would be shaped, gets an estimate of its rows from its length and is wrapped when it comes near
  the view (the rows in view and a view and a half above and below) or the caret. The line at the
  top of the view stays put when estimates above it or in it are corrected, and a view scrolled to
  the end stays at the end, its last row at the bottom. The row count, the content height, the
  scroll bar and `TextAreaScrollInfo`'s row queries past lines not wrapped yet are estimates until
  those lines are shown; they stay consistent with the scroll offset, so the rows in view (and a
  gutter's numbers for them), Ctrl+End, PageDown, Go to Line and a scroll to a line's first row are
  exact. A key that moves the caret by rows (ArrowUp and ArrowDown, PageUp and PageDown, Home and
  End on a wrapped row) wraps the caret's lines first, so it moves over real rows wherever the view
  is.

- `TextArea`'s stateful highlighter keeps far less of a large file: the state a line is entered
  with every 64 lines (or 32 KB), and spans only for the painted lines, each with its entry and exit
  state, instead of every walked line's spans and states (about 450 MB once a 100 MB file was
  scrolled to its end). A line shown again is highlighted again from the checkpoint before it; a
  walk that reaches a checkpoint below an edit with the state it holds passes over the unchanged
  lines after it, so jumping to the end after an edit near the top walks a few dozen lines, not the
  file. A visuals change keeps the states and recolours the shown lines. An edit no longer moves a
  per-line array the size of the file.
- `TextArea` takes no copy of its text on focus unless an `on_edit_complete` callback is installed,
  and reads none on focus loss unless the content epoch moved; the callback still fires only when
  the text really changed (an edit undone back to the same text does not fire it).
- The undo history's baseline keeps several windows of edited text over its copy of the buffer, so
  the first key after a jump of more than a megabyte copies a few bytes instead of the whole text
  again; it is compared and diffed part by part, never put together for an outside change.
- `TextArea::with_text` keeps a text without `'\r'` as it is instead of copying it a character at
  a time, and `normalize_line_endings` copies such text whole.

- `TextArea` keeps no copy of its text for its line index and no string per wrapped row.
  - The line index holds each source line's length and its rows (byte ranges of the line, kept
    only for lines that wrap or are long), in chunks under a Fenwick tree, so the line holding a
    byte or a row, and where a line starts in bytes and rows, are logarithmic lookups. It follows
    each edit by the bytes the edit changed, which the undo history now keeps in an edit journal
    by content epoch (edits, undo and redo, input-method compositions), instead of comparing the
    whole text with a copy of it on every keystroke. A write from outside the area that the
    history has not recorded yet is found by comparing the buffer with the history's own copy, as
    recording it does; text set from scratch indexes and wraps the text afresh.
  - An edit rewrites the entries of the lines it touched and the rest of their chunk (a few
    hundred lines at most) and moves no row of any other line, where it moved every row below it
    and, for a scroll watch, every entry of its row map.
  - Rows are read through the buffer when painted or measured. The strip repaint still covers
    exactly the rows whose painted text changed: the journal keeps the text a lone edit removed
    (up to 4 KB), so the rows it replaced can be read as they were.
  - In a 100 MB source file the area holds about 360 MB less (working set 318 MB after open, was
    674 MB; 908 MB after 50 keys, was 1263 MB), and a keystroke's event in the middle of the file
    takes 20-25 ms where it took 50-73 ms, and at the end 0.1-5 ms where it took 17-33 ms.

- `TextArea` stays fast on very long lines (minified JSON, logs; a 10 MB file of 2 MB lines).
  - A keystroke inside a long line (8 KB or more) with word wrap on re-makes only the rows around
    it: the rows before it stay, and the re-wrap stops at the first row past it that starts where
    an old one did, moved by the edit; the rows after only move. The rows are those a wrap of the
    whole text makes, and the strip repaint still covers exactly the rows that changed.
  - A font whose shaping of ASCII text is one glyph per byte at one advance (Cascadia Code: its
    ligatures are same-width alternates; worked out once per font from its tables) measures and
    wraps ASCII lines without shaping them, to the same bits. The first wrap of 10 MB of minified
    JSON takes about 0.1 s, where it took 4.4 s.
  - A long row (4 KB or more; an unwrapped line) keeps pen checkpoints every 2 KB, made as far as
    something asked and carried over its edits, so the caret, a selection edge, a click, a vertical
    caret move, centre and right alignment, and the sideways scroll to the caret measure a couple
    of kilobytes of it, where they measured everything before that point (and put those
    megabyte-long prefixes in the shape cache). Positions are the same to 1e-6: the measure of the
    whole prefix, for any shaping effect that reaches back less than 256 bytes.
  - A long row paints only the clusters in view, plain or highlighted (a colour run is cut to the
    view), where it drew the whole line and measured every colour run left of the view on every
    raster. A stateful highlighter's spans that are in order and apart (most highlighters') are
    found for each painted row by binary search, not by looking at every span of the line.
  - Restoring a sideways scroll on a rebuilt unwrapped area reads the kept widths of long rows and
    skips short rows that cannot be wider than the widest so far.
  - A long row or line holding right-to-left or complex-script text (Hebrew, Arabic, the Indic
    scripts, Thai, Tibetan, Myanmar, Khmer, Hangul jamo and their kin, or a directional formatting
    character) is measured, painted and wrapped whole, as before: rustybuzz takes a shaping's
    script and direction from the first strong character of the text it is given, so a window or a
    cut of such a row would be shaped unlike the whole (a cut starting in Hebrew drawn reversed).
    The cut a long row paints reaches 64 bytes past the view on either side, so contextual forms at
    the view's edges keep their context. Checkpoints an edit in a row's trailing whitespace leaves
    past its text, and rows asked for before the next layout re-wraps new text, no longer panic.
    The ASCII fast path also counts the features rustybuzz always enables (`Harf`, `HARF`, `Buzz`,
    `BUZZ`) and each language system's required feature when it decides whether a font qualifies.
    At a size whose scale is not a power of two, the re-wrap from an edit can break a row whose
    width is within a few ulps of the wrap width one cluster apart from a whole wrap.

  In a 10 MB minified JSON file, a keystroke in the middle of a line takes about 20-30 ms where it
  took 0.9 s (wrap on) and 0.2 s (wrap off); select all 37 ms where it took 5 s unwrapped; a click
  11 ms where it took 137 ms.

- `TextArea`'s undo history records edits, not copies of the text: a step holds where it edited,
  the text it removed and the text it inserted, and the caret before and after, so typing into a
  100 MB file costs a few bytes per step where it cost a copy of the file (17–35 ms per keystroke, and
  about 1.2 GB over 50 keystrokes). Undo takes the edits back, redo reapplies them; a group of edits (an indent, a
  typed word) is one step. A change written from outside the area is found by comparing the text
  once by common prefix and suffix and recorded as one replacement. The byte budget
  (`TextAreaHistory::set_byte_budget`, `DEFAULT_UNDO_BYTE_BUDGET`) and `memory_bytes()` now count
  the edited text the steps hold, so typing never reaches the budget and only large pastes and
  replacements are dropped past it (never below `MIN_UNDO_STEPS`). The history still keeps one copy
  of the text, to compare outside changes against; it is not counted.

- A focused text widget rebuilt by the app no longer gets the old one's selection when the buffer's
  content epoch moved after the last input event and before the rebuild (the remembered text is
  then unknown; see `TextRevision`), even if the write left the text the same. Rebuilds after the
  widget's own input are unaffected.

- A frameless `TextArea` (`with_frame(false)`) holding more text than it shows scrolls on the
  over-scan band like a framed one: a scroll inside the band (a wheel notch, an arrow key past
  the last line) moves the cached text instead of painting it again, and a typed key repaints
  only the rows of the lines it changed. It clips its band to the padded inner rows through
  `backbuffer_band_clip_y`, and the host's background shows through as before. At device scale
  1 it shows exactly the pixels it showed unbanded at every whole-pixel scroll offset; at a
  fractional scale it does wherever the scroll since the band was painted is a whole number of
  physical pixels, and elsewhere the text sits up to half a physical pixel from where a fresh
  raster puts it, as in a framed area. The caret, and a gutter a host draws from the scroll
  watch (`with_scroll_watch`), are drawn at the exact live offset, so after such a scroll they
  can sit up to half a physical pixel from the blitted text rows, as in a framed area. Memory:
  such an area now retains a band of about twice its inner height (half a view above and below
  the view) between paints, where it kept a buffer of its own size, and the first paint and a
  scroll that leaves the band raster that taller band.
- `TextArea` stays fast on large files. A keystroke re-wraps only the source lines it touched
  (the area keeps a line index of the text and splices the new rows in), where it re-wrapped the
  whole text; and wrapping measures each line from one shaping of it, where it shaped every growing
  prefix (seconds per frame at 1k lines, minutes at 100k). Lines that cannot reach the wrap width
  are not shaped at all when the font only positions marks and never turns an ASCII character into
  several glyphs (a monospaced code font such as Cascadia Code); fonts that kern, track, morph
  (AAT) or can multiply ASCII glyphs are shaped, as are lines with a character the font does not
  map itself. Rows break between glyph clusters only, so a letter and its accents, an emoji
  sequence or a ligature is never split across rows (it could be inside a long unbroken token). In a release build at 800 × 600, a 100k-line file
  opens to its first frame in about 0.25 s with word wrap on and 0.07 s with it off, and a
  keystroke and the frame after it take about 15–20 ms. The stateful highlighter reads its lines
  from the same index, so the area keeps one copy of the text rather than two. Wrapping keeps the
  long lines of a file out of the shared shape cache.
- A `TextArea` rebuilt on the same `TextAreaHistory` (an app that rebuilds its editor on a zoom
  step, wrap toggle or theme change) takes over the wrap and the stateful highlighting of the area
  dropped before it, so a rebuild scrolled to the end of a long file does not wrap and highlight it
  again from the top. The highlighting is kept only for a highlighter of the same type at the same
  `revision()`: a type whose instances highlight differently (one per language) must report a
  different `revision()` for each, or the new area shows the old colours. A theme change still
  re-highlights through the visuals epoch. The wrap is kept only for the same font, size, width
  and typography settings. The layouts of the 4 histories parked most recently are kept (per
  thread), and a history's goes when the history is dropped, so an app with many documents open
  does not keep a copy of every one's text and rows. The rebuilt area publishes its rows to its
  scroll watch at once, so a line-number gutter beside it is right from the first frame.
- A `TextArea` with a stateful highlighter no longer re-rasters on every async-state signal: its
  `revision()` is in the cache signature, so only a revision bump (or an edit) repaints it.

- Scroll bars show whenever their content overflows, by default. `ScrollBarVisibility::default()`
  and the global `current_scroll_visibility()` are now `AlwaysVisible` (was `VisibleWhenNeeded`),
  so the default floating bar is painted without hovering in every widget that follows the global
  policy: `ScrollView` and the views built on it, `TextArea`, `RichTextEdit`, the Markdown editor
  and the combo-box popup. A bar is still hidden when its content fits. A bar that does not
  auto-hide is at full opacity from its first frame instead of fading in, and a floating one rests
  at its full `bar_width` (10 px by default) instead of the 2 px `floating_width`, so it can be
  seen and grabbed without hovering; hover still highlights the thumb. The theme's resting
  `scroll_thumb` is darker to match, about 3.5:1 against the track or better in both themes
  (dark: white at 0.40 alpha, was 0.18; light: black at 0.50, was 0.18), with
  `scroll_thumb_hovered` / `scroll_thumb_dragging` raised to 0.55 / 0.70 (dark) and 0.62 / 0.75
  (light). Auto-hide (a floating bar out of sight until hovered, dragged or touch-panned, thin at
  `floating_width` and growing on hover) is opt-in:
  `set_scroll_visibility(ScrollBarVisibility::VisibleWhenNeeded)` for the whole app, or
  `ScrollView::with_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)` for one view, with the
  default `Floating` style. Apps that relied on the old default get it back that way. The `thin()`
  preset's 2 px rest now shows only under auto-hide.

- A `TextArea` edit made through a bound `TextEditState` by someone else (another view writing
  back, a find-and-replace, a reload the app does not clear) is now an undo step of its own,
  recorded when the area next edits, undoes or redoes: undo takes it back as one step and a redo
  no longer overwrites it. Before, it only became where the next step started, so undo jumped back
  past it. Text the program sets as a baseline (`set_text`, `set_text_as_undo_baseline`,
  `with_text`, `clear_undo_history`, `TextAreaHistory::clear`, or text already in the state when
  the area binds it) is still not a step. An input-method composition shown in the buffer is
  cancelled before any edit, undo or redo, so a preedit never becomes part of a step, and a
  composition whose range an outside write made stale is dropped without deleting text. A write
  that does not call `note_text_change` is not seen. Migration: an app that loads text into a bound state
  after building the area, and does not want it undoable, calls `clear_undo_history` (or
  `TextAreaHistory::clear`) after loading.

- `TextArea` undo groups typing, as text editors do: a run of typed characters is one step, as is
  a run of Backspaces or of Deletes, so Ctrl+Z after typing "this" removes the word, not the "s".
  A step ends at a word boundary (VS Code's rule: a space or punctuation typed after a word
  starts a new step, which the word typed right after one separator joins, so "this is" undoes to
  "this" and then to ""; after two or more separators the next word starts its own step; `_` and
  `'` are word characters), at a caret move, click or selection change, at a switch between
  typing and deleting, and after a pause of a second or more (read from the UI clock, so a
  virtual clock drives it in tests). Paste, cut, Enter, Tab, word and selection deletes, an
  input-method commit, a key-chord edit and an outside change (including
  `TextAreaHistory::record_outside_change`) are steps of their own. Redo reapplies whole steps.
  A run continues on an area rebuilt on the same `TextAreaHistory`. Typing into a run replaces
  the step's end snapshot rather than adding one, so the history's memory grows per step, not per
  keystroke.

- `Visuals::for_preference(ThemePreference::System)` gives the palette of the OS theme instead of
  always the dark one. A build with `default-features = false` keeps the dark palette for `System`
  unless it turns `system-theme` on.
- Ctrl+Tab and Ctrl+Shift+Tab (and the Cmd / Meta variants) go to the app's global key handler
  (`App::set_global_key_handler`) before focus traversal, so an app can claim them, say to switch
  document tabs. A handler that returns `true` for the chord stops the traversal; `false` leaves
  it as before. Widgets still never see the chord, so a widget that consumes plain Tab cannot trap
  focus. While a modal is showing the handler is not offered the chord and focus traverses; a
  `ModalSheet::with_key_passthrough` sheet blocks the offer too, a known limitation (the `App`
  cannot tell a passthrough sheet from any other modal). Migration: a global key
  handler that answers `true` for every key (a recorder) now swallows Ctrl+Tab; make it answer
  `false` for keys it does not act on.
- Ctrl+PageUp and Ctrl+PageDown (and the Cmd / Meta variants, with or without Shift) are left
  unconsumed by every text widget (`TextField`, `TextArea`, `RichTextEdit`,
  `RichMarkdownEditWidget`), so they reach the app's unconsumed-key path and global key handler
  while a text widget is focused, say to switch document tabs. Plain and Shift+PageUp / PageDown
  still move the caret or scroll.

- A `TextArea` keystroke or frame no longer walks the whole file: the caret's row is found by
  binary search, a raster visits only the rows near its clip, a left-aligned line is placed
  without measuring it, and a scroll watch answers its row queries from the line index (see
  Breaking above) instead of a row map rebuilt from every row.

### Fixed

- `TextArea`: a click, a vertical caret move, the caret, the selection, the input-method area and
  `insert_bar_position` place a character boundary at its pen in one shaping of the row under the
  row's script and direction (inside a ligature or a letter with its accents, at an even share of
  the cluster per character), which on a left-to-right row is where the row paints it. A
  right-to-left row has no bidi pass yet: its boundaries sit at the advance of the text before
  them, as before. A click used to sum each character's own advance, so with a kerned or
  contextual proportional font it drifted from the painted text along the row: up to 45
  characters (300 px) off on a 3.8 KB row in Liberation Sans and 136 characters (1000 px) on a
  12 KB row; the caret sat a kerning pair off its glyph. The colour segments of a highlighted row
  are drawn at the same pens; on a left-to-right row under the row's script and direction, so a
  segment starting in another script than the row is shaped as the whole row shapes it, and on a
  right-to-left row each under its own, so its Latin words and digits read left to right. A long
  row's click, key and paint shape a window of it, and keep the last four windows shaped, so they
  cost less than before and a steady frame with a selection shapes none. A row measured whole (a
  short one, or a long one of right-to-left or complex-script text) is shaped once per text, not
  per frame: such rows are kept per thread, those under 64 KB bounded by count and by the memory
  they hold, longer ones in four slots of their own, the least recently used dropped first.

- `TextArea`: a keystroke in a long wrapped line no longer looks through the line for the letter
  that decides its script and direction when the line has none (a line of digits or box drawing):
  the line keeps its shaping hints and the byte of that letter across edits, and works them out
  again only for an edit before that letter, or one that puts a letter into a line with none. A
  keystroke in a 1.4 MB line of box drawing took 20 ms and takes 8 ms.

- `TextArea::insert_bar_position`, the input-method candidate area and the caret paint right after
  a text is set with the caret at its end, or after a width change, put the caret on its real row
  rather than on an estimate of the rows of a line far from the view: every layout now wraps the
  lines around the caret's for real, as it does those in view.

- `TextArea`: text set over a long unwrapped row whose characters fall elsewhere (a middle pen
  checkpoint inside a character while the last one is not) no longer panics in a click, a vertical
  caret move or a paint before the next layout; every checkpoint is checked against the text.
- `TextArea`: writes into the shared buffer from outside the area that the history has not recorded
  yet (Notewell's rendered Markdown view writing back) no longer re-index, re-wrap and re-highlight
  the whole text from the second one on: each is journaled from the one before, so the wrap
  re-wraps the lines it touched.
- `TextArea`: an edit journal entry the new text does not bear out rebuilds the line index with a
  plain wrap of every line, instead of handing the edited line's old rows to whatever line starts
  where it did (wrong rows, or a panic re-wrapping a long line from them).
- `TextArea`: a long row holding Hangul is measured and painted whole, like other scripts whose
  shaper differs: rustybuzz's Hangul shaper turns `calt` off, so a window starting in a Korean
  comment drew `->` without the ligature the whole row draws.
- `TextArea`: a keystroke inside a long wrapped line no longer reads the whole line to decide
  whether it may be re-wrapped from the edit; the answer is kept with the line.

- A highlighted `TextArea` line paints in time proportional to its length and draws only the
  colour runs in view. Each run's position was measured from the start of the line, so a long
  unwrapped line took seconds (2 KB) or never painted (minified JSON); the paint now walks the
  line once, carrying kerning and ligatures across colour boundaries so every run lands where it
  did, skips runs left of the view without filling the shape cache, and stops at the right edge.
- A typed character in a `TextArea` repaints only its line strip, as an edit through the
  shared state already did: the edit's re-wrap now survives until the strip is planned.
- A `TextArea` strip repaint matches a full raster at its edges. The rows copied into the cached
  planes are placed at the band's anchor, not the live scroll offset, so an edit that also
  scrolls the caret into view (typing on the bottom visible line) is not cut off; and the strip
  repaints whole device rows after clearing them, so anti-aliased and LCD-filtered edge pixels (the
  frame's corners) no longer build up over the last raster. A full repaint into the retained band
  buffer clears it first for the same reason. The framework works out the strip's device rows once
  and hands them to the widget in the new `BackbufferCache::partial_strip_y`, so the rows cleared,
  repainted and copied are the same at any device scale; and when the published planes cannot be
  updated in place the widget is told to repaint everything (`partial_allowed` false) rather than
  only its strip.
- `TextArea` painting no longer copies the whole text every raster and every caret blink.
- An unwrapped `TextArea` bound to a `TextAreaHistory` no longer measures every line of its text
  when it is built (6.4 s for a 100k-line file): the restored sideways scroll is clamped by
  measuring lines only until one is wide enough, and not at all when there is none to restore.
- The pointer over a `TextArea`'s or `RichTextEdit`'s scroll bar (thumb or track) is the arrow,
  not the text I-beam. `ScrollView` and the Markdown editor already showed the arrow there.
- A `TextArea` scroll offset set from outside the scroll bar lands on a whole pixel, where the
  next layout leaves it: `set_scroll_offset`, `scroll_rect_into_view`, a key that moves the caret
  out of view and the scroll place an area rebuilt on a `TextAreaHistory` returns to. Each stored
  a fractional offset that the next layout rounded, so the view moved again by under a pixel on
  the frame after, with no event behind it, and the scroll watch a gutter paints from read the
  unrounded value until then. `scroll_rect_into_view` and the caret scroll round outward, so the
  rect or the caret's line stays wholly in view; a restored place is within half a pixel of the
  recorded one. `ScrollbarAxis::clamp_offset` settles by the same rule.
- Moving a `TextArea`'s caret without selecting (an arrow key, Home / End, a click) no longer
  repaints its text. The collapsed caret is drawn over the cached text, yet its position was part
  of what invalidated that cache, so every caret move repainted all the text it had cached.
  Creating, changing or clearing a selection still repaints, and an edit's strip repaint still
  holds when the caret moves before the paint.
- A `TextArea` strip repaint covers everything that changed since the band was last painted, so
  no stale row is left: edits each followed by a `layout` but not by a paint all repaint (the
  changed rows wait for the paint instead of for the next layout); an edit that lands between
  the `layout` that planned a strip and its paint, or after a layout that re-anchored the band
  unpainted, takes a full repaint; and the rows a muted range (`with_muted_range`) falls on before
  and after an edit repaint with it, since the edit moves the text under the range. Anything
  besides the text changing since the last paint (a resize, a scroll out of the band, a
  selection, focus, hover, a sideways scroll, the muted range or the highlighter's revision)
  still repaints the whole band.
- A typed key in a `TextArea` whose host rounds the size `layout` returned before setting its
  bounds repaints only its strip again. The key's own re-wrap measured the rounded bounds, a
  width the rows were not wrapped at, so it wrapped every row afresh and the next layout wrapped
  them all again; and the strip was planned for the size `layout` signed and refused at the
  paint, whose bounds differed. The rows now stay wrapped at their width within the half-pixel
  tolerance the layout already allowed, and the size is compared with the one the last raster
  painted at.
- A `TextArea` strip repaint reaches as far as the edited lines' ink can, not one line cell: at
  a tight line spacing (`with_line_spacing` below about 0.5) a tall script face's or an emoji
  fallback's glyphs, and stacked combining marks at any spacing, put ink several cells past
  their own, which the cell-high strip cleared and did not repaint (and the neighbouring lines
  whose ink reaches into the strip were skipped). The strip's height now comes from the LCD
  coverage mask geometry the text is drawn with, and the strip repaints every line whose ink can
  reach it.
- A `TextArea` scrolled to the end of a text whose scroll range ends on a half pixel (a line
  pitch such as 17.55 px makes it) draws its text on the same pixels as a fresh raster at that
  offset, framed or not. The scroll offset settles on a whole pixel, half a pixel past such an
  end, but the band was anchored at the unrounded end, so the cached text was blitted half a
  pixel off there and at every offset scrolled to inside that band. The band now anchors on the
  settled offset and its over-scan reaches the settled end, so an idle frame there re-anchors
  nothing.

- An SVG picture loaded through a markdown view's remote image loader (`HttpRemoteImageLoader`
  included) or `decode_image_bytes` no longer reads the files its `<image href>` names: only
  `data:` urls draw. Before, usvg's default resolver read any path the SVG named, with no size
  cap, so a web SVG could make a native app open a network share (an SMB connection that can
  hand over the user's credentials on Windows), a device or a pipe. The new
  `SvgParseOptions::without_external_files()` is how such bytes are parsed; the other SVG
  helpers still read files, for an app's own assets.

## [0.8.2]

### Fixed

- A text field the app rebuilds while it has focus, showing the same text, carries on with the
  caret and selection the user had, including one a click or drag just made. Typing "bob@" into
  a field that is re-created mid-typing now leaves the next key after the "@": before, a field
  with `select_all_on_focus` (and a `NumberEdit`'s field) selected all of its text, so the next
  key wiped it, and a field without it put the caret at the start. A rebuilt field showing other
  text (another record at the same place), or rebuilt while the click that focused it is still
  held, gets focus as a new field does, and focus moved by Tab, a click or a focus request still
  selects all as before.
- The rich Markdown editor's link row selects its address as it takes focus, like every other
  one-line field, so typing replaces an existing link's address instead of going in front of it.

## [0.8.1]

### Fixed

- The on-screen keyboard's suggestions and autocorrect work from a Windows checkout made with
  `core.autocrlf=true`: the embedded word list read with CRLF line endings kept a carriage return
  on every word, so no typed word was known, "teh" was not corrected to "the" and the strip
  offered "Tehran\r". The list's parser now ends a line at "\r\n" as well as "\n", and the
  repository's new `.gitattributes` checks text files out with LF on every platform.

## [0.8.0]

0.7.14 was not published on its own: its changes, below, ship in this release.

### Added

- The on-screen keyboard shows a suggestion strip above the keys while typing in a text field:
  up to three words for the word being typed, from the English engine below. On Android it is
  Gboard's toolbar row (the microphone keeps its slot at the right end); on an iPhone it is the
  predictive bar, three equal slots with thin dividers. The best word sits in the middle, in bold
  when it is the pending autocorrect; on an iPhone the typed word, in quotes, sits on the left
  while an autocorrect is pending. Tapping a word puts it in place of the typed one with a space,
  as one undoable edit; tapping the quoted word keeps it, adds a space and learns it. The strip
  follows only on-screen typing: a physical key, platform text or dictation blanks it. Numeric
  pads and password fields have no strip, as on the phones.
- Autocorrect on the on-screen keyboard: ending a word with a space, punctuation (`. , ! ? ; :`, a
  closing quote, parenthesis or bracket) or Enter puts the engine's confident correction in its
  place, as one undoable edit with the separator; Enter's correction lands before the field
  submits. Backspace right after takes it back ("the " gives "teh "), learns the word and calls
  `on_learned_words_changed`; any other key, tap or caret move in between makes it a plain
  Backspace. Never for physical keys, dictation, password or numeric fields, or a field with
  `autocorrect: false`. One Ctrl/Cmd+Z after a correction gives the typed word without the
  separator.
- `Widget::caret_word()` returns the word before the caret, the next character and whether
  nothing is selected (`CaretWord`); the strip reads it each frame. The default builds it from
  the text; `TextField` and `TextArea` read only the word.
- A `TextField` with a completion list (`with_text_suggestions`) reports `autocorrect: false`:
  it completes the app's own names, which English corrections would break. Its
  `replace_before_caret` refilters an open list and updates the touch handles as a typed edit
  does, and reports `false` when its filters refuse the text, so a refused correction still types
  its separator.
- `RichTextEdit` and the markdown editor report `autocorrect: false`: their edits can't replace a
  word as one undo step, so they get a blank strip and no autocorrect.
- `Widget::replace_before_caret(bytes, text)` (default: can't): put text in place of the bytes
  just before the caret as one edit. `TextField` and `TextArea` implement it, so one undo after a strip tap
  puts back the typed word with the caret after it; other text widgets get the word selected and
  typed over. A strip tap edits nothing unless the field still has its word right before a
  collapsed caret, and the strip goes blank when the caret leaves that word (a tap in the field,
  an undo) or sits inside a word.
- `TextField::with_autocorrect(false)` turns a field's suggestions off (names, formulas, part
  numbers); its strip stays blank at the same height.
- `on_screen_keyboard::add_suggestion_vocabulary(words)` adds the app's terms to the keyboard's
  shared engine each run; `import_learned_words(text)` restores the user's learned words,
  `export_learned_words()` returns them, and `on_learned_words_changed(|text| …)` calls the app
  with that text whenever the user teaches the keyboard a word, so it saves then without polling.
  `current_suggestions()` returns the strip's current words and pending autocorrect.

### Changed

- The keyboard is taller by the strip's row (Gboard's 43 dp toolbar row, which was there only
  with a voice provider; the iPhone's 44 pt predictive bar) for every text field that isn't a
  password field. The height depends only on the field, so it holds while words come and go,
  and `target_panel_height` reports it before the keyboard first paints.

- A phone held sideways (the viewport wider than tall and under 500 logical px tall) gets the
  platform's short landscape keyboard: on an 844 x 390 phone the iPhone keyboard is 207 pt with
  its predictive bar (was 304), leaving the app 183 pt, and Gboard's is 223 dp with its number row
  and toolbar (was 354), leaving 167. Portrait keyboards are unchanged.
- `TextArea::with_autocorrect(false)` turns a text area's suggestions and autocorrect off (code,
  part lists); its strip stays blank at the same height.

### Breaking

- `TextInputHints` has a new public field, `autocorrect: bool` (`true` in `SINGLE_LINE`
  and `MULTI_LINE`, `false` in the default). Migration: a struct literal that names every field
  adds `autocorrect: true` (or `false` for a field that isn't prose); one built from
  `SINGLE_LINE` or `MULTI_LINE` needs no change; one built with `..TextInputHints::default()`
  now gets autocorrect off, so a prose field builds with `..TextInputHints::MULTI_LINE` or sets
  `autocorrect: true`.
- `on_screen_keyboard::style::Style` has a new public field, `suggestion_row_height`, and
  `KeyAction` a new variant, `Suggestion(u8)` (a strip slot). Migration: a `Style` literal adds
  the field; an exhaustive `match` on `KeyAction` adds the arm.
- `TextInputHints::default()` and `Widget::text_input_hints`'s default (which returns it) now
  have `autocorrect: false` (otherwise `TextInputHints::MULTI_LINE`), as does a host's hint-less
  `set_text_input_focused`: a custom widget that takes text itself (a sheet cell, a formula box
  wrapping a private field) gets a blank strip and no autocorrect unless it says it holds prose. `TextField` and `TextArea` still report their own flag (on unless turned off).
  Migration: a custom widget holding prose overrides `text_input_hints` with `autocorrect: true`.

## [0.7.14]

### Added

- Word suggestions and autocorrect for the on-screen keyboard, without UI yet:
  `widgets::on_screen_keyboard::SuggestionEngine` (also at `on_screen_keyboard::suggest`).
  `SuggestionEngine::english()` searches an embedded English list (SCOWL sizes 10 to 50 with
  people's and places' names and abbreviations, 72,657 words, 731 KB uncompressed and about
  226 KB gzipped; notice
  in the crate's new `THIRD_PARTY_NOTICES.md`, which an application that ships agg-gui includes).
  `suggest(word)` returns up to three `Suggestion`s, best first, each a `Completion` or a
  `Correction` in the typed word's case ("Teh" gives "The", "i" gives "I"), and an `autocorrect`
  word to put in place of the typed one on space or punctuation. Corrections weigh keyboard
  slips: a neighbouring key costs about half a far one, swapped, doubled and missed letters and a
  missed apostrophe less, so "youd" becomes "you'd"; a word that is itself a word ("cant",
  "its") is only offered its contraction. On a tie the lower-case word goes before a name
  ("will" before "Will"); a name replaces a lower-case typo only when no lower-case word is
  within reach and it is one cheap slip away; a list word spelled with capitals ("UT", "Nov",
  "Kevin") is known only as spelled, and in lower case it competes as a correction ("kevin"
  becomes "Kevin", "abel" becomes "able"); a noun's possessive ("word's") is offered only when an apostrophe
  was typed; and a curated list of profanity, sexual terms and slurs is never offered or
  autocorrected to (typed on purpose, such a word is left alone). Autocorrect never replaces a known word (the list,
  names, `dogs'`-style possessives, learned or vocabulary words), a token with anything but
  letters and apostrophes (`Cube_2`, `=Width/2`, `3mm`), a word with capitals inside it or all in
  capitals ("CPU", "PETG"), or a single letter other than "i", and needs a clear margin over the
  next candidate. Learned words (`learn`, `forget`, `undo_autocorrect`) are suggested and never
  corrected; the app persists them with `export_learned` / `import_learned` (one word per line).
  `add_vocabulary(words)` supplies the app's own terms ("chamfer", "infill") each run: known and
  suggested, never exported; chat words ("ok", "lol", "btw") come built in the same way.
  `word_before_caret(text)` gives the token to ask about. A suggestion takes under 0.4 ms
  natively (optimised build); the first call parses the list in about 2 ms.

## [0.7.13]

### Fixed

- Tooltips show again after a press whose release went to another window, such as a press that
  opens a native file box. The window losing activation (`App::on_window_deactivated`) now ends
  the press for the central tooltip controller and for the `Tooltip` wrapper, as a release would;
  before, both kept treating the button as held and showed no tip anywhere until the next click in
  the app. As after an ordinary click, the pressed widget's own tip waits for the pointer to leave
  and come back.

## [0.7.12]

### Changed

- The on-screen keyboard's Enter key puts the keyboard away after the field takes Enter when the
  field's Enter finishes it: `EnterAction::Done` (the tick of a one-line field, the default for a
  `TextField`), `Search` and `Go`. The field gets `Key::Enter` first, so a `TextField` runs
  `on_enter` and applies its value (`on_edit_complete`) exactly as before, then loses its focus as
  with the hide chevron, and the keyboard slides down. On the iPhone layout, which has no hide
  key, this is the keyboard's own way out. A many-line field's return arrow still starts a new
  line, and `Next`, `Previous` and `Send` keep the keyboard up. New
  `EnterAction::puts_keyboard_away` says which actions do.

## [0.7.11]

### Added

- `ReorderList`: a vertical list of caller rows the user reorders by dragging. Rows stack top to
  bottom with a gap (`with_gap`), each at the list's full width and its own height. A mouse press
  that moves past a few px lifts the row (only within `with_handle_width(px)` of the left edge
  when set); a finger drags from the handle strip (`with_handle_width`, default
  `DEFAULT_TOUCH_HANDLE_WIDTH` = 48 px), so a finger elsewhere still scrolls the page. The lifted
  row follows the pointer on a shadow (`with_lift_fill` sets its card colour) while the others
  slide aside; a drop in a new slot reorders the list's own rows and calls
  `on_reorder(from, to)` (remove at `from`, insert at `to`). Escape, a lost pointer capture, or a
  second finger puts the row back. A press that does not drag is a tap (`on_tap(index)`), and
  controls inside a row keep their own clicks. Alt+Up / Alt+Down move the row holding focus.
- Edge auto-scroll for drags inside a `ScrollView`
  (`widgets::scroll_view::edge_scroll`): a dragging widget calls `request_edge_scroll` while its
  drag lasts and `end_edge_scroll` when it ends, and the innermost `ScrollView` on the pointer's
  path that can scroll scrolls itself while the pointer is near (or past) a visible edge, faster
  the closer it is. Only views the drag's own pointer events pass through take part, so a view
  the pointer merely crossed earlier never scrolls for it; make the request while handling the
  drag's pointer event. The view re-delivers the pointer to the drag as the content moves, through
  `invalidate_cursor`, so the drag needs no wiring to the view. `ReorderList` uses it.

## [0.7.10]

### Fixed

- Text the owner writes into a `TextField` (`set_text`, a text-cell write the field takes up,
  a `with_key_intercept` rewrite) is now the baseline `on_edit_complete` measures against, as
  `mark_text_committed` makes it. Before, the baseline stayed the text the field was focused on,
  so typing that text back after an owner's write committed nothing: from 20, an owner's Up step
  to 21, then typing 20 and Enter left the owner at 21 while the box read 20. Enter or focus loss
  after an owner's write with nothing typed since now commits nothing (the owner holds that
  text). Writing the text the field already holds moves nothing, so an owner echoing the user's
  uncommitted text back keeps the commit.
- Ctrl+Z / Ctrl+Y with nothing to undo or redo no longer call `on_change`.

## [0.7.9]

### Changed

- A `TextField::with_key_intercept` callback that consumes a key after writing the field's text
  cell to a different text now leaves that text shown at once and wholly selected, as
  `NumberEdit`'s own stepping does. An owner that steps a number through the intercept (a
  `NumberEdit` built `with_arrow_stepping(false)`) gets the spinner behaviour with no extra call:
  from 20, Up then 5 reads "5", where it read "521" (the field took the new text on its next
  layout, caret at the start). A consumed key that leaves the text as it was leaves the caret and
  selection where they were. Taking the new text drops the field's undo history, as any outside
  write of the text does.

## [0.7.8]

### Added

- `TextField::select_all()` and `NumberEdit::select_all()`: select the whole text, caret at its end,
  as Ctrl+A does. A caller that refills a field (`set_text`, `set_value`, which put the caret at the
  start) calls it so the user's next keystroke replaces the new value.

### Changed

- Up / Down in a `NumberEdit` leave the whole stepped value selected, as a number spinner does. A
  digit typed after a step replaces the value: from 20, Up then 5 reads "5", where it read "521"
  (writing the stepped text put the caret at the start). The next Up / Down steps on from the
  stepped value, and the caret keys (End, arrows) move from the selection as before.

## [0.7.7]

### Added

- `AnchorPicker`: a compact 3 x 3 grid of small cells, the selected one filled with the theme's
  accent, that picks a horizontal and a vertical anchor at once (`AnchorChoice { h, v }`, each an
  `AnchorSide` of `Start`, `Center` or `End`) — which side or corner of a part stays put, or how
  text aligns. Columns run left to right from `h = Start`; rows follow the Y-up convention, so
  `v = Start` is the bottom row and `v = End` the top. It binds an `Rc<Cell<AnchorChoice>>` like
  `SegmentedControl`, reports user changes through `on_change(FnMut(AnchorChoice))`, picks a cell
  on release over the cell pressed, moves with the arrow keys when focused (clamped at the edges),
  tips each cell with the caller's `with_cell_tooltip` text and lets GUI automation find a cell by
  `with_cell_name` or its tooltip. Its default side, 24, fits a property row (`with_side`). The
  demo gallery shows one.

## [0.7.6]

### Changed

- A finger's tap clicks where the finger went down, not where it lifted. A fingertip rolls a few
  pixels between landing and lifting, so a tap that landed just inside a small target and lifted
  just outside it used to click beside the target, and one that landed beside it and rolled on
  clicked it. The touch emulation now sends the tap's `MouseDown` and `MouseUp` at the landing
  point, where its landing `MouseMove` already put the pointer, and a finger's moves within the
  tap tolerance (`TOUCH_SCROLL_THRESHOLD`) no longer move the pointer, so hover, press and release
  agree on one target. Once the finger moves past the tolerance it is a drag as before: the press
  at the landing point, the moves following the finger, the release where it lifted. Long presses
  (already at the landing point), held long presses, pinches and cancels are unchanged. A widget
  that read the release point of a tap, or relied on hover following a finger that had not yet
  moved past the tolerance, now sees the landing point.

## [0.7.5]

### Fixed

- A `QrView` on a text source (`with_text_source`) shows a new value of the shared string on the
  next frame that paints the view, with no other invalidation of the view. Before, the string was
  compared only inside `paint`, which does not run while the cached bitmap is clean, so a URL the
  shell wrote later showed only after something else dropped the cache. The view now compares the
  string, and the size, with those its bitmap was painted for when the framework asks for its
  cache before deciding whether to raster. Writing the string still requests no frame and dirties
  no ancestor: a clean retained layer above the view (a `Window` on a GPU backend) is composited
  without visiting it, and `animation::request_draw` outside event dispatch dirties no layer. A
  writer outside dispatch calls `animation::signal_async_state_change()` after writing; its walk
  marks that layer dirty, and the view's own comparison then finds the new text.
- A `QrView` resized by less than half a pixel shows its modules at the new size; before, a size
  `layout` set, or a change under half a pixel through `set_bounds`, kept the old bitmap while its
  pixel size stayed the same.

### Changed

- A cached `QrView` answers `Widget::depends_on_async_state` with `false` while it has no
  children: its text and size are compared at the raster decision and its colours and quiet zone
  never change, so a worker's result or queued idle work no longer re-rasters it.

## [0.7.4]

### Fixed

- A cached `Label` that its parent lays out at trial sizes before sizing it (at width 0, then at a
  huge width, then at the room it gets, calling `set_bounds` after each pass) keeps its cached
  bitmap when it ends each frame at the size and with the lines it was rastered with. Before,
  `set_bounds` dropped the bitmap on every size change, so the trial sizes re-rastered the label
  on every frame its parent laid out: during a part drag in MatterCAD, six tab labels re-rastered
  on each of its 62 frames. The label now notes the size and wrapped lines its bitmap was
  rastered with, and compares them with the current ones when the framework asks for its cache
  before deciding whether to raster; a paint that did not fill the bitmap (while `buffered` is
  `false`, or a parent painting the label by hand) does not count as the bitmap's. The size is
  compared exactly, so a sub-pixel change that keeps the bitmap's pixel size (which moves centred
  text, an ellipsis cut or the ink overhang's clip) still re-rasters. Setters still invalidate as
  before.
- A wrapped `Label` laid out at a new width inside a box that keeps its size shows its new line
  breaks on the next frame; before, the cached bitmap kept the old breaks until something else
  re-rastered it.

## [0.7.3]

### Fixed

- `NumberEdit`'s Up / Down step does nothing on text the box cannot read as a number (a number
  still being typed such as `"-"`, `"."` or `"-."`, letters, a half-typed parser entry such as
  `"2i"`) or on an expression (`"=10*2"` with expression entry on): no value change, no
  `on_edit_complete`, and the text stays as typed. An empty or whitespace-only box steps from its
  last good value, the one Enter and focus loss put back, so clearing a box holding 5 and pressing
  Up commits 6. Before, the step read all such text as the error value (0 under the default range)
  and committed 1 or -1, skipping the put-back to the last good value that Enter and focus loss
  apply. A step on readable text, the parser's included, is unchanged.

## [0.7.2]

### Added

- `Widget::depends_on_async_state`: whether an async-state change (`animation::async_state_epoch`
  advancing: a worker's result arriving through `UiQueue::signal_async_state_change`, idle work
  queued with `ui_thread::run_on_idle`, `run_on_idle_after` or `set_interval`) can leave the
  widget's retained pixels stale right now. `true` by default, which keeps the old behaviour:
  `App::paint` marks the widget dirty when the epoch moves, and its CPU backbuffer or retained GL
  layer rasters again. A widget whose cache is already invalidated by its setters, its layout
  signature, the theme and typography epochs, a size change or event dispatch answers `false`,
  and then keeps its cache through a wake that changed nothing it shows. The walk still visits
  the children of a widget that answers `false`; a container keeps `true`, as a child's setter
  dirties the child's cache, not its ancestor's.

### Changed

- A cached `Label`, `Hyperlink`, `TextField`, `TextArea` or `RichTextEdit` no longer re-rasters
  when a worker's result arrives or idle work is queued, unless that changed something it shows.
  Before, every such wake re-rastered every cached widget on screen, though a label's pixels
  depend only on its own text and styling. `Label` and `Hyperlink` answer `false` while they have
  no children; `TextField`, `TextArea` and `RichTextEdit` answer `false` while they have no
  children and their cache signature is current (for a `TextField`, with its bound text, hint,
  enabled, reveal and insets cells read as its next layout would), so a bound cell changed after
  this frame's layout is still caught; a `TextArea` with a highlighter keeps `true`, as the
  highlighter may read any state. `MenuBar`, `Window`, `MarkdownView`, image widgets and every
  container keep `true`.

  Migration: a custom widget with its own retained cache (`backbuffer_cache_mut` or
  `backbuffer_state_mut`) that wants the same answers `false` from `depends_on_async_state`
  while everything drawn into its cache is invalidated without the epoch, and `true` otherwise.
  A widget that delegates its cache to an inner built-in (a host wrapping a `RichTextEdit`, say)
  forwards `depends_on_async_state` too, or keeps re-rastering after each wake as before.

### Fixed

- `Label::set_dim` invalidates the label's cached bitmap, so the dimmed colour shows on the next
  frame; before, it showed only after something else re-rastered the label.
- `TextArea::set_word_wrap` shows the new wrapping on the next frame: whether lines wrap is part of
  the area's cache signature, where before the cached bitmap kept the old wrapping until something
  else re-rastered it.

## [0.7.1]

### Added

- `paint_work::paint_work()` (also `agg_gui::paint_work()`) returns a `PaintWork`: the calling
  thread's running totals of widget CPU backbuffer rasters (`backbuffer_rasters`: first rasters,
  re-rasters of a stale cache and band dirty-strip updates, not cached blits) and text-mask
  rasters (`text_mask_rasters`: text mask cache misses, not hits). Read it before and after a
  frame and take `PaintWork::since` to see the raster work that frame did, so a test can prove a
  widget warmed up ahead of time paints its next frame from its caches. The totals are per
  thread and only grow.

## [0.7.0]

### Added

- `ForwarderEvent::PenDown`: a stylus's press, delivered as a mouse press and marked as a pen's
  (`touch_emulation::last_press_was_pen`). The web shell sends it for a `pointerType` of `"pen"`. A host that matches
  `ForwarderEvent` exhaustively needs an arm for it, one reason this release is `0.7.0`.
- `touch_emulation::last_press_raises_on_screen_keyboard`: whether a text field focused now raises
  the on-screen keyboard (the latest press was a finger's or a pen's, or the app asked for any
  press with `on_screen_keyboard::set_rises_for_mouse`, for a test bench driven with a mouse).
- `input_profile::on_screen_keyboard_wanted(profile, max_touch_points)`: whether a shell turns the
  on-screen keyboard on (a phone or tablet, or any screen that takes touch), and
  `input_profile::forced_mobile_profile`, the profile a page forcing the mobile layout gets.

### Changed

- **Breaking:** `input_profile_from_hint` lets the operating system decide: a Windows, Linux or
  ChromeOS user agent (or `userAgentData.platform`) is `Desktop` whatever `pointer_coarse` says,
  where a coarse pointer alone used to make it `MobileOther`. A touchscreen desktop with a mouse
  (Chrome on Windows reports `(pointer: coarse)` there) no longer runs as a phone: no 1.15 UX
  zoom, no finger-sized menu bar, and popup menus sized by the press that opens them. Mobile
  profiles come from iPhone, iPad, iPod and iOS names, Android, a Mac user agent with a coarse
  pointer (iPad-mode Safari), or a coarse pointer on a system this doesn't name.
- **Breaking:** the on-screen keyboard rises for a text field only when the latest press was a
  finger's or a pen's: a tap on the field, or a tap that led to its focus (a tapped button opening
  a dialog that focuses its field). A field focused by a mouse click, or with no press at all (Tab
  before any press, a focus requested at startup), gets no keyboard and no lift, and a mouse click
  that moves focus to another field puts a raised keyboard away. A page that reports a phone on a
  desktop with a mouse (device emulation, a coarse-pointer report) no longer slides the keyboard
  up over a dialog the mouse opened. A finger's or pen's tap on the field that already has focus,
  or on an open menu's search field, raises a keyboard that is down, and a focused field the app
  rebuilds in place keeps the keyboard as it was. A menu's text entry raises the keyboard only
  after a finger or a pen too. A press the on-screen keyboard takes (a tap or click on a key)
  leaves the latest press as it was, so a focus its Enter moves keeps the keyboard up. Migration:
  a test or host that focuses a field without a finger and expects the keyboard now taps the field
  (`App::on_touch_start` / `on_touch_end`), or raises it itself with `set_text_input_focused`.

## [0.6.2]

### Added

- `walk_painted(root, visit)` visits every painted widget in the order painting paints it, each
  with its `PaintPlacement` (where painting puts it and the clip it paints under, the window the
  one `find_widget_visible_rect` uses). Children drawn on top of their siblings come after the
  rest; a subtree painted in the overlay pass comes after the whole tree, in that pass's order,
  clipped by the window alone; hidden subtrees and those under a widget that suppresses paint are
  never visited. The visitor returns a `PaintWalk`: `Descend`, `Skip` (leave out what the subtree
  paints in place; its overlay-pass descendants are still visited) or `Stop`. Each widget's
  visible rect from the walk equals `find_widget_visible_rect`'s.
- `PaintPlacement::visible_rect(size)`: the part of a placed widget that shows, `None` when
  nothing does. `find_widget_visible_rect` answers through it, unchanged.
- `painted_over(root, target_id, stop_before_id, is_layer)` lists the rects of what paints after a
  widget and overlaps the part of it that shows: later siblings and panels, what floats over it,
  and its own descendants. Every such widget is listed whole (its visible rect) and not looked
  into, so an opaque page over the target lists as the page; only the widgets `is_layer` accepts,
  which the host knows paint nothing of their own (a full-window overlay holding a few buttons),
  are looked into instead of listed. A listed widget whose children are clipped to a rect wider
  than its bounds lists the box around its visible rect and what of that clip lies over the
  target. The walk ends at `stop_before_id`, which with everything after it is left out. It errs
  on the side of listing too much, so a spot clear of every rectangle is clear of every widget
  painted over the target, as far as `is_layer` is right; what a widget paints past its own bounds
  (a shadow, under its parent's clip), `paint_overlay` drawing and app-level popups are not listed.
- `nearest_clear_spot(region, hard, soft, size, ideal)` places a box of `size` inside `region`,
  overlapping no hard obstacle, covering the least area of the soft ones, then as near its ideal
  lower-left corner as that allows (ties: the higher, then the further left), or `None` exactly
  when no position fits. The search is exact, over the grid every grown obstacle edge and bend of
  the covered area makes, with no sampling, and a box wholly inside a soft obstacle covers exactly
  its own area of it wherever it sits, so only the distance decides between such spots.

## [0.6.1]

### Added

- `find_widget_visible_rect(root, id)` gives the part of a widget that shows on screen: its
  rectangle in root logical space cut by every clip painting puts it under (each ancestor's
  `clip_children_rect`, a row's per-column `child_paint_clip`, child transforms, and the window
  alone for a subtree painted in the overlay pass). A widget scrolled wholly out of a
  `ScrollView` gives `None`, one scrolled half out gives the half that shows. `None` too when no
  painted widget carries the id: it or an ancestor is hidden or suppresses paint (an `Opacity`
  faded to 0). The window is the root's bounds, wherever the root is placed, less what the
  on-screen keyboard's lift pushes off its top. `find_widget_screen_rect` is unchanged.
- `widget::paint_geometry` is the replay of painting's transform and clip chain this answers
  from (`paint_placement`, `PaintPlacement`, `intersect`, `screen_aabb`, `to_whole_pixels` and
  the transform steps), moved here from agg-gui-automation, which re-exports it unchanged.
  `paint_placement_in` takes the window as a rectangle, for a window away from the origin.
- `Widget::passes_scroll_zoom_and_drops` (default `false`) lets a widget take presses while
  scrolling, zooming and file drops pass through it and its subtree to whatever lies beneath, a
  sibling layer under it included, as if its `hit_test` were false for those events alone: the
  wheel (a trackpad pinch included, which arrives as a marked wheel), a two-finger touch gesture
  that starts over it (`MultiTouch`), and file drags and drops (`FileDragHover`, `FileDropped`,
  `FileDataDropped`). Inside an active modal the wheel passes the same way; an app-level overlay
  (`hit_test_global_overlay`) still takes it. Presses (a one-finger touch included), hover and
  keys are unchanged, and so is every widget that does not opt in.

## [0.6.0]

### Added

- A `bytemuck` feature (off by default): `gl_renderer::AaTexVertex` implements `bytemuck::Pod`
  and `Zeroable`, so a renderer views a slice of them as bytes with `bytemuck::cast_slice`.
  agg-gui-wgpu turns it on.

### Changed

- **Breaking for crates that also depend on agg-rust:** agg-gui builds on agg-rust 2.0.0 (it
  required 1.1.0). `CompOp`, `LineCap`, `LineJoin` and `TransAffine`, which agg-gui re-exports,
  and every other agg-rust type in its API (`PathStorage`, ...) are agg-rust 2.0.0's. Such a
  crate must require agg-rust `2.0.0` too, or its agg-rust types are not the ones agg-gui takes
  and returns. agg-rust 2.0.0's own break is in its pixel buffers: a `RowAccessor` borrows the
  bytes (`RowAccessor::new_with_buf(&mut pixels, width, height, stride)`, a safe call) where it
  took a raw pointer inside `unsafe`, and `row_ptr`, `RowInfo` and `ConstRowInfo` are gone.

### Fixed

- `Framebuffer::new` and `Framebuffer::resize` no longer wrap the size of a huge framebuffer. The
  byte count is computed without overflow, so on a 64-bit target 32768 x 32768 gets a buffer of
  the right length, and a size that cannot be drawn into panics at once with a message that
  names it: one whose bytes do not fit an allocation (over `isize::MAX`, which wasm32 reaches at
  2 GiB), or whose row does not fit the renderer's `i32` stride (a width of 2^29 pixels or more,
  whatever the height, which `Framebuffer::new(1 << 29, 0)` used to accept). Before, a release
  build made the buffer too short and the first draw into it failed.

## [0.5.24]

### Added

- A `Splitter` side can collapse by a pull tab on its bar:
  `Splitter::with_collapse_tab(CollapseSide, SplitterCollapsed)`. The bar carries a 48-unit tab
  on the side facing the pane that stays, painted with the bar as one shape, with a chevron
  pointing the way the side will move. A click on the tab, or a double click on the bar,
  collapses the side or brings it back (the second press of a double click on the tab, which
  lands where the tab was, is swallowed so the pane there never sees it); a finger dragged
  across the tab toward the middle opens it and toward the edge closes it; a mouse drag on the
  tab, like a plain drag on the bar, only resizes. Collapsed, the
  side takes no room and the bar stays at the edge with its tab; a click brings it back at the
  width it had (the ratio is kept while collapsed), and dragging that bar pulls the side out,
  the bar following the pointer once it reaches where the open bar can sit. No drag collapses.
  `with_collapse_tooltips(hide, show)` gives the tab its tooltip, `with_bar_color` the bar's
  colour (translucent colours darken on hover too), and `is_collapsed`, `bar_rect` and
  `collapse_tab` read it back. Splitters without a tab are unchanged.
- `SplitterCollapsed` is the shared, clonable collapsed state, two-way like `SplitterRatio`: the
  tab writes it, and a host write lands at the next layout, so a host can save the choice and
  make other views follow it.
- `BarTab` is the bar and tab on their own (placement, paint, gestures, tooltip, hover), for a
  host whose collapsible side is not a `Splitter` pane: it places the bar with `BarTab::place`,
  routes pointer events through `BarTab::on_event` (which hands a plain bar press back as
  `BarTabResponse::BeginResize`, and answers a toggle with `BarTabResponse::Toggled`, after
  which the host re-places the bar and calls `BarTab::update_hover`), paints it from `paint_overlay`, claims the pointer where
  `BarTab::claims` says and answers `tooltip_text` from `BarTab::tooltip`.

## [0.5.23]

### Added

- A menu can have a text entry, a search field at its top: `MenuItem::takes_text` marks a
  `widget_row` as the menu's text entry. The menu opens with the highlight on it and its widget
  keeps the keyboard focus while the menu is open. Typing (characters, Space, Backspace, Delete,
  `Event::TextInput`) and Escape reach the widget first wherever the highlight is, and while it
  is highlighted every key but Up and Down does, so Left and Right move its caret (in a
  `MenuBar` too) and Enter is its own. A key the widget ignores goes on to the menu, so Escape
  on an empty field closes it, and Enter it leaves to the menu picks the first row under it
  that has an action (a search's best result). Menus without one are unchanged.
- `PopupMenu::replace_items` swaps an open menu's rows while it stays open and keeps its row
  widgets, so a search field keeps its text and focus while its results change;
  `PopupMenu::focus_text_row` and `PopupMenu::text_row_highlighted` go with it.
- `TopMenu::with_row_widgets` gives a `MenuBar` menu the widgets its widget rows host, made as
  it opens, and `TopMenu::with_items_update` with a shared `MenuItemsUpdate` lets something
  inside the open menu (its search field) replace the menu's rows.
- `Widget::modal_text_input_active` lets an active modal layer say it is taking typed text with no
  focused widget for it (`MenuBar` answers it from `PopupMenu::text_entry_focused`). While it is
  true, `App::wants_ime` is true, so the native IME and the web shell's hidden input switch on, and
  `App::layout` raises the on-screen keyboard (search hints: lower case, a search Enter key),
  lowering it again when the menu closes unless a focused text field holds it. `Event::ImePreedit`
  reaches the field as `Event::TextInput` does. `App::ime_cursor_area` stays `None` for it, so the
  candidate window and the web input are not placed at the field's caret. Space on another
  highlighted keyboard-focusable row stays that row's.
- A `MenuBar` passes its open menu's row widgets' draw needs on (`Widget::needs_draw`,
  `Widget::next_draw_deadline`, through `PopupMenu::row_widgets_need_draw` and
  `PopupMenu::row_widgets_draw_deadline`), so a search field's caret blinks. Another host of a
  `PopupMenu` with row widgets ORs those two into its own.
- `PopupMenuState::forget_rows` drops the submenu path, scroll, aim and highlight that indexed
  rows which have been replaced.

## [0.5.22]

### Added

- `Button::disabled_colors(&Visuals)`, the `(fill, stroke, text)` a disabled text button is
  drawn in, is public, so a widget that paints its own button can look disabled the same way.

### Fixed

- Tooltips show for the widget under the pointer in a reactive shell: a pointer move that
  changes which widget supplies the tip asks for a frame, so moving between widgets that repaint
  nothing on hover (disabled buttons) no longer leaves the last tip up over the wrong widget or
  shows no tip at all. A move that keeps the same tipped widget still asks for nothing.

## [0.5.21] - 2026-11-22

Every change since 0.5.1. Of the versions between, 0.5.5, 0.5.6 and 0.5.13 were published,
each with the changes made up to it; the others were not published on their own.

### Added

- A length limit (or any other judge) on a multi-line text area: `TextArea::with_text_filter`,
  the same `Fn(inserted, resulting_text) -> bool` as `TextField::with_text_filter`, judges every
  insertion (typing, Enter, Tab, paste, the context menu's Paste, an IME commit, a multi-line
  indent) before it lands. A refused edit leaves the text, caret and undo history as they were; a
  refused insertion of several characters is first cut to its longest leading part the filter
  accepts, at a character boundary, and inserted as one undo step, so a paste fills the area up
  to its limit. A multi-line indent is refused whole (0.5.21).

- A one-shot capture of the next drawn frame: `frame_capture::request_frame_capture(region,
  on_done)`, callable from a click handler with no access to the shell, makes a frame get drawn
  even when the app is idle and delivers that frame (or `region` of it, a `Rect` in window
  coordinates: logical, Y-up, as the root's children's bounds are) once to `on_done`, on the UI
  thread on a later frame, as a `CapturedFrame` (tight RGBA8, top row first, with its pixel width
  and height) or a `FrameCaptureError` (`DeviceLost`, `Unavailable`, `RegionEmpty`). Shells take
  the queue with `take_frame_capture_requests` and convert regions with `region_in_pixels`; a
  request dropped undelivered reports `Unavailable`, and a region with a non-finite field is
  `RegionEmpty`. The call returns a `#[must_use]` `FrameCaptureRequestHandle`: keep it while
  waiting; dropping it (or `withdraw()`) withdraws the request, so an app that stops waiting
  (no frame painted in its time limit) leaves nothing queued, a read already started is
  abandoned with its buffer released, and the callback never runs (0.5.21).

- Who queued the idle work: `ui_thread::next_due_owner()` (and `UiQueue::next_due_owner`) returns
  the time `next_due` reports with the `&'static Location` of the call that queued that delayed
  action or interval, its type named `ui_thread::WorkOwner`. `run_on_idle_after` and
  `set_interval`, free functions and `UiQueue` methods, are `#[track_caller]`, so an app's own
  `#[track_caller]` helper reports its caller's line; work queued from another thread names that
  thread's call site, and an interval keeps its setup line across runs. An immediate action
  (`run_on_idle`) has no owner: the read answers `None` while one waits. The read changes nothing;
  a host that arms its idle timer from `next_due` reads it beside (0.5.20).

- Who armed the wake: `animation::peek_next_draw_owner()` returns the earliest scheduled-draw
  deadline (the one `peek_next_draw_deadline` returns) with the `&'static Location` of the call that
  asked for it, its type named `animation::DrawOwner`. `request_draw_after`,
  `request_draw_after_tagged` and `schedule_draw_after` are `#[track_caller]`, so an app's own
  `#[track_caller]` helper reports its caller's line. The read never perturbs the signals; a host
  compares it where it arms its wake timer. `debug_draw_report` names the owner beside the
  deadline (0.5.19).

- A retained layer that may stretch: `Widget::retained_layer_may_stretch` (default `false`) lets
  a widget whose clean `GlFbo` layer is drawn under another scale than it was rastered at (a zoom
  in progress) have it composited stretched through the new
  `DrawCtx::composite_retained_layer_scaled` instead of rastered again; a backend without it
  (the default answers `false`) rasters as before. A node editor's cards use it so each step of a
  zoom is a composite, and raster crisply once the zoom settles (0.5.17).

- Work that needs no frame: `frame_demand::notify_work()` says queued work waits (an executor's task
  a promise woke) without asking for a frame, and `frame_demand::set_work_hook` is how a shell that
  can run such work between frames hears it; without a work hook it is a plain `notify()`.
  `ui_thread::run_between_frames()` is what that shell runs: the drain (`invoke_pending_actions`),
  then the hooks an app added with `ui_thread::add_between_frames_hook` for work it otherwise runs
  only inside a frame, so a load awaiting many promises in turn no longer waits a display frame
  per await (0.5.16).

- Touch event times: `App::on_touch_start_at`, `App::on_touch_move_at` and `App::on_touch_end_at`
  (the plain forms plus `event_time: Option<web_time::Instant>`), `InputForwarder::platform_at`
  and `InputForwarder::forward_at` (which pass it to the touch entry points), and
  `TouchMouseEmu::on_start_at`, `on_move_at` and `on_end_at`. The long press is judged by when the
  finger landed, moved and lifted on the UI clock, not when a slow frame let the event be handled:
  a drag or a lift inside `LONG_PRESS_DELAY` stays a drag or a tap however late it is handled.
  A hold whose landing carried a time fires from the frame poll only once a whole frame has begun
  after the deadline, so moves made before it have been delivered; a move stamped after the
  deadline fires it at once. `None` (and the plain forms) use the handling time, as before
  (0.5.15).

- `animation::last_input_at() -> Option<web_time::Instant>`: when the user last made input on this
  thread, on the UI clock (`clock::now`, so virtual in tests). Every `App::on_*` entry point that
  carries the user's input records it (pointer, wheel, trackpad, keys, modifiers, text and IME,
  touch, file drag and drop), as does what directly follows from it (touch-emulated mouse events,
  the on-screen keyboard's keys, dictated text); draw requests, scheduled draws, layout, paint,
  cursor re-evaluation and window activation do not, nor do the events a platform sends unprompted
  (the held modifiers repeated unchanged, empty text, an empty composition with none showing). A
  host holds expensive work between frames back until input has been quiet for a while, which the
  draw signals cannot tell it: they move for the framework's own redraws too.
  `animation::note_user_input()` records input from a source that doesn't go through `App`
  (0.5.14).

- `ComboBox::refresh_item_fonts()` and `ComboBox::item_font_refresh_handle() -> ComboBoxFontRefresh`
  (`ComboBoxFontRefresh::refresh()`): say that the fonts a `with_item_font_fn` resolver answers may
  have changed (a face finished downloading). Each row is asked once more the next time it paints
  in the open list and redraws in the new answer, back to the combo's own font when the answer is
  now `None`; rows never painted are still never asked, and a draw is requested so an open list
  updates without input. The handle is a cheap `Rc` clone a host keeps after handing the combo to
  a widget tree. Without a refresh a row is still asked once (0.5.11).

- `widget::previewed_child() -> Option<usize>`: during a widget's `preview_event`, the index of
  its child that the routed event is dispatched into next, from the path `App` chose (an active
  modal, a global overlay under the pointer, else the ordinary hit). A root hosting layers over
  its main content can tell a press aimed at the content from one aimed at a dialog, popup or
  overlay above it without hit-testing again. `None` outside a preview, during every `on_event`
  (even in a dispatch nested inside a preview) and when a stale path names a child that is gone; a
  dispatch nested inside a preview restores the outer answer, also when a preview panics (0.5.9).

- `MenuItem::description(text)`: a smaller, muted (`text_dim`) description under a menu row's label,
  wrapped to the popup's width (never elided); the row grows by its lines (mouse and touch) and
  stays one row: hover, hit area and keyboard cover it, marks and label sit on
  `RowLayout::line_rect`, and a fitted popup widens for it only up to
  `fit_width::DESCRIPTION_MEASURE_EMS` (22 ems), wrapping it past that. Rows without one are
  unchanged. New: `RowLayout::description_height` and `description_text_rect`, `menu::row_heights`
  (0.5.7).

- `mouse_button_held(MouseButton) -> bool`: whether a mouse button is held down, as of the last
  pointer event `App` processed, whichever widget (if any) heard it. A release counts even when it
  reaches only an ancestor (the pressed widget's subtree left the tree mid-press) or no widget at
  all, and the window losing activation lets go of every button. Touch emulation's finger presses
  count as the button they are dispatched as. A widget that keeps its own "press under way" state
  (a drag source waiting for the pointer to travel) asks it on each `MouseMove`, which carries no
  buttons, and ends a press whose release it never heard (0.5.4).

- A picture says its own pixel density and `MarkdownView` and the rich editor lay it out by it:
  a PNG whose `pHYs` chunk says 144 ppi (5669 px/m) is a 2x picture and shows at half its pixel
  size in logical points, so a high-density screenshot appears at the size it was taken at, pixel
  for pixel on a 2x screen (`image_density`: 2x, 3x or 4x only when both axes are within 1 ppi
  of 144, 216 or 288 ppi; everything else is 1, including no chunk, an unknown unit, 72 or 96 ppi,
  print resolutions such as 300 dpi and every other format, so existing pictures show as before). `image_pixel_density` reads it from a file's bytes,
  `encode_png_rgba_at_density` writes a PNG that says it, a host that decodes pictures itself
  passes it on with `RemoteImageDone::deliver_rgba_at_density`, and the rich editor offers
  `RichImageCache::loaded_with_density` and `document_view::image_display_size_at_density`.

- In a browser the right-click menu's Paste in `TextField`, `TextArea` and `RichTextEdit` reads
  the system clipboard too, as the touch toolbar's does (`navigator.clipboard.readText()` inside
  the click, pasted when the read resolves), so text copied in another app pastes. The app's own
  last copy keeps its rich flavour.

- In a browser the touch toolbar always offers Paste in an editable field and pastes what the
  phone's system clipboard holds: the tap reads it with `navigator.clipboard.readText()` and the
  text lands in the field when the read resolves (a refused or empty read pastes nothing and is
  logged once). Native builds still read the clipboard directly.

- Touch text selection in `TextField` and `TextArea`, as on Android and iOS: a long press selects
  the word under the finger and sliding on extends by whole words; a handle at each end (Android's
  teardrop, iOS's lollipop, by input profile) drags that end by character, never past the other,
  scrolling a `TextArea` when dragged past its edge; a floating Cut / Copy / Paste / Select all
  toolbar (the text menu's actions) shows above the selection on release and hides while a handle
  moves; a tap on the selection toggles it, a tap elsewhere places the caret, which on Android gets
  a draggable caret handle for four seconds; a long press past the text places the caret and offers
  Paste (offered only with text on the clipboard). A long press takes the character under the
  finger; handles move by whole characters (emoji with skin tones, flags, ZWJ sequences and
  combining accents stay whole) and a long press on an emoji selects just it; a password field is
  selected whole and never offers Cut or Copy. Handles whose caret a ScrollView scrolled away are
  neither drawn nor hit; a handle held past a `TextArea`'s edge keeps scrolling, faster the
  further out; the toolbar stays above the on-screen keyboard and inside the window, and a swipe
  that starts on one of its buttons presses nothing. Typing, a mouse press, losing focus and being
  disabled hide it all. The mouse is unchanged.

- `claim_long_press_drag()`: a widget handling a long press's right press keeps the finger, so the
  right button stays down, the slide arrives as moves and the lift as the right release
  (`TouchMouseEmu::hold_long_press`).

- `animation::schedule_draw_after(delay) -> ScheduledDraw`: a scheduled draw that can be withdrawn.
  `ScheduledDraw::cancel()`, or dropping the handle, takes the deadline back, so a watchdog for
  work that finished early no longer paints an idle window once more for nothing. Several can be
  pending at once, each with its own deadline; the host wakes for the earliest of them and of the
  `request_draw_after` deadline (`peek_next_draw_deadline`, `App::next_draw_deadline`), and
  cancelling the earliest hands over to the next. Scheduling and cancelling the earliest call the
  `frame_demand` hook, so a sleeping web loop re-arms its timer or sleeps outright. A due one is
  served like a `request_draw_after` deadline (`wants_draw` promotes it, `is_pending()` turns
  false); a paint before it is due keeps it; `reset_draw_signals` withdraws every one.
  `request_draw_after` is unchanged: fire and forget.

- `frame_demand`: a per-thread hook every draw, layout and idle-queue request
  calls (`set_hook` / `notify`), so a shell whose loop sleeps while idle
  wakes for requests made outside its loop. `ui_thread::next_due()` /
  `UiQueue::next_due()`: when queued work needs a drain.
  `animation::reset_draw_signals()`: clear every draw signal, a future
  deadline included. `tilt::enable_requested()` /
  `fullscreen::requested()`: peek at a pending request.

- `Widget::modal_hover_passes_outside` (default `false`): a modal that answers `true` lets pointer
  moves outside its bounds hover the widgets under the pointer as usual, so a light-dismiss panel
  with no backdrop leaves the cursors beside it showing (a splitter's resize pointer), including
  after `App::refresh_cursor`. Presses, releases and keys still go to the modal, and a drag it
  captured keeps every move.

- Long press: a finger held still for `LONG_PRESS_DELAY` (500 ms) within `LONG_PRESS_SLOP` of where
  it went down, with no second finger, is a right press and release at the touch-down point, so
  every widget that opens a context menu on a right click opens it on a long press. The finger is
  then spent (its moves and lift emit nothing); a shorter tap is still a left click and a drag is
  still a drag. An idle app is woken for it. While the hold fills, `long_press_cue()` gives the
  point (logical, Y-up) and progress from `LONG_PRESS_CUE_DELAY` (150 ms), and `App::paint` draws
  a thin accent-coloured ring around the finger (`set_long_press_ring_drawn(false)` leaves the
  drawing to the app). `last_press_was_touch()` says whether the latest press came from a finger,
  and `on_long_press(listener)` is told each time one fires (agg-gui-web-shell vibrates for
  10 ms there). A hold on the on-screen keyboard types its key instead. `TouchMouseEmu` gains
  `poll`, `long_press_deadline`, `long_press_progress`, `take_long_press` and `cancel_long_press`.

- `ShortcutKey::F(n)`: a menu shortcut can be a function key. `MenuShortcut::parse` reads `"F1"`
  ... `"F24"` (either case; a lone `"F"` is still the letter), it matches `Key::F(n)`, and it is
  written by its cap's name (`F1`, `⇧F2` on a Mac). agg-gui-shell's native menu bar shows it with
  AppKit's function-key character; like every chord without Command it is shown but left to the
  window. A crate that matches `ShortcutKey` exhaustively needs an arm for it.

- `MarkdownView::with_end_spacing(false)`: drops the gap a paragraph, heading or list leaves below
  itself after the document's last block, so a view boxed by its own padding (a tooltip) has as
  much space under its last line as over its first. The default (`true`) keeps the gap, as before.

- `MarkdownView::with_paragraph_spacing(lines)` and `DEFAULT_PARAGRAPH_SPACING` (0.65): the gap a
  paragraph, heading or list leaves below itself, in lines of the body font, so a tooltip can keep
  its help line right under the name (MatterCAD passes 0.25). The default is unchanged.

- `MarkdownView::with_emphasis_color(color)` (and `emphasis_color()`): `*emphasis*` draws in that
  colour instead of the body text colour, so a secondary line such as a tooltip's help text reads
  as secondary; links keep the link colour. Without it emphasis draws as before.

- `Opacity` widget: wraps one child and paints it at an opacity read on every paint from a shared
  `Rc<Cell<f64>>` (`Opacity::new`) or a closure (`Opacity::from_fn`), so an animation drives a
  fade without rebuilding the tree. At 1 it adds nothing (no layer); between 0 and 1 the subtree
  renders through one compositing layer at that alpha and takes input as usual; at 0 it paints
  nothing, its global overlays included, the pointer passes through to what is behind and keyboard
  focus leaves it, while layout keeps its space.

- `Widget::suppresses_paint()` (default `false`): while true the paint traversal skips the widget
  and its whole subtree, inline and global overlays, without touching layout. `Opacity` uses it at
  opacity 0.

- `claim_web_shortcut(key)`, `release_web_shortcut(key)` and `is_web_shortcut_claimed(key)`: an app
  claims more Ctrl/Cmd shortcuts (with or without Shift, never with Alt) from the browser, so the
  web keyboard bridge `preventDefault()`s them after forwarding them; claiming `'s'` keeps "Save
  Page As" from opening when the app saves. The clipboard and undo set (C, X, A, Z, Y) stays
  claimed as before; nothing else changes until an app claims a key.

- `ModalSheet::centred_room(available)`: the largest panel a centred sheet draws within a host of
  that size (the host less the edge margin on every side, never negative), and the margin itself
  as `modal_sheet::EDGE_MARGIN` (24). A host sizing something to match the panel, such as a
  remembered dialog size it wants the sheet to draw at exactly, no longer copies the number.

- `web_adapter::install_keyboard_listeners_while(belongs, on_key)`: the web keyboard and clipboard
  bridge for a canvas that shares its page. While `belongs()` is false a key or clipboard event is
  the page's: not forwarded and never `preventDefault()`ed. `install_keyboard_listeners` is
  unchanged (it owns every key).

### Fixed

- A frame lays the tree out when a widget in it asked to be drawn (`Widget::needs_draw`), not only
  when its layout key changed or a layout was requested: `LayoutTracker::needs_layout_for` (which
  `layout_if_needed` and the shells now decide by). A widget that steps an animation or a status
  in `layout` and asks for its frames through `needs_draw` relied on every layout asking for the
  next frame (below); without that it would be drawn forever and never laid out. Such a frame
  leaves the invalidation epoch alone (0.5.17).

- An app laid out in the room above the on-screen keyboard
  (`on_screen_keyboard::set_resizes_layout(true)`) no longer lays its whole tree out again on
  every painted frame: the end of each layout sets the keyboard lift again, and
  `keyboard_scroll::request_lift` now asks for a draw only when the lift's target changes, so a
  layout that changed nothing leaves the invalidation epoch, and the next frame's layout key,
  where they were (0.5.17).

- A finger held still on an idle app long presses: once the hold is past its deadline, `App::paint`
  requests the layout whose poll fires it, since the shells lay out only when the layout key moves
  or a layout is requested (0.5.15).

- A widget inside a showing modal (a `ModalSheet`'s dialog) lets go of its hover when the pointer
  moves off it: a move inside the modal sends the widget the pointer left the same `(-1, -1)`
  hover-clear move the ordinary route sends, also when a release re-resolves hover. A `Button` in
  a dialog used to light up the first time the pointer reached it and stay lit. A `Button` also
  clears its hover and press on `MouseLeave` (0.5.13).

- A `Button`'s focus ring shows only for focus the keyboard gave (Tab), and draws over the
  button's fill, so an opaque fill no longer hides it. The `App` records how focus came in the new
  `WidgetBase::focus_visible`: a keyboard move shows it, a press hides it (also on a widget that
  already had focus), and a requested focus or a replacement taking focus after a rebuild keeps
  the last answer. Pressing a button and sliding off it before letting go, or a click that
  rebuilds the clicked button, no longer leaves a ring; Space and Enter still activate the
  focused button (0.5.13).

- While a drag holds the pointer capture, the `(-1, -1)` hover-clear move no longer goes to a
  widget on the capture's branch (inside the captured widget or an ancestor of it), with or
  without a modal: the clear bubbles, so the drag's owner heard a move to `(-1, -1)` mid-drag
  (0.5.13).

- A `FlexRow` laid out with an unbounded height (a column in a scroll view reading its natural
  height, `available.height > 1e9`) anchors its `VAnchor::CENTER` and `VAnchor::TOP` children
  within the height it reports, the tallest child, instead of the offered height, where they
  landed some 1e307 px up, off screen, while their siblings sat at the bottom. A fit-width
  `FlexColumn` laid out with an unbounded width likewise anchors its `HAnchor::CENTER` and
  `HAnchor::RIGHT` children within the width it reports. Layouts with a finite offer are
  unchanged (0.5.10).

- A press whose widget is rebuilt away mid-drag (a list rebuilt with fewer children than the
  pressed one's index) keeps its pointer capture on the deepest ancestor still in the tree, which
  now receives the remaining moves, the release and a later `MouseCaptureLost`, wherever the
  pointer is. The capture used to be dropped silently, so the release went to whatever was under
  the pointer and nothing that saw the press start heard it end. A two-finger gesture capture
  follows the same rule. The capture is still dropped when only the root would be left.

- `input_profile_from_hint` and `platform_from_name` recognise a platform named `iOS` or `iPadOS`
  (Chrome's `userAgentData.platform` on an iPhone), which used to read as an unknown touch device;
  the demo passes the user agent along as a fallback.

- A password `TextField` no longer copies or cuts its text: Ctrl+C / Ctrl+X, Ctrl+Insert,
  Shift+Delete and the right-click menu (whose Cut and Copy are now disabled there) all leave
  the clipboard alone.

- A paint no longer discards a future scheduled draw: `clear_draw_request`
  (which `App::paint` starts with) clears a `request_draw_after` deadline only
  once it is due. The idle queue's drain arms a timed draw for its next
  delayed action or interval just before the paint; dropping it left a
  reactive host asleep with that work queued until the next input.

- On-screen keyboard: a tapped key's preview goes 100 ms after the lift, and a held key's alternates
  open at 380 ms, even when nothing else repaints. `App::paint` clears every scheduled draw as a
  frame starts, and the wakes the press and lift asked for were cleared by the very frame they
  also asked for, so an idle shell slept until the next caret blink or other repaint (the preview
  stayed up for up to a second on a phone). The keyboard now asks again on every paint until the
  moment passes. On the Gboard keyboard the letter preview is a circle 1.4 key widths across,
  centred over the key, with a soft shadow (`Style::preview_shadow`); the iPhone balloon is
  unchanged.

- A wheel over a markdown code block or table that scrolls sideways passes its vertical part
  to the page: the block takes only the sideways part, and only when the gesture is mostly
  sideways. A Mac trackpad's vertical two-finger scroll carries a little sideways drift, and
  over a wide block it used to scroll nothing.

- A `ScrollView` at the bottom of a travel that ends on a half pixel keeps following growing
  content under stick-to-bottom: the offset rounds to a whole pixel, half a pixel past the end,
  which no longer counts as away from the bottom.

- A `ScrollView` moves its content at once when input scrolls it (the wheel, a scrollbar drag
  or a click on the track, a middle-button pan, a keyboard lift, `scroll_rect_into_view`), not
  at the next layout: a press that arrives after such a scroll and before the next painted
  frame lands on what the scroll put under the pointer, and widget lookups report where the
  scroll put a row. On a slow GPU the next frame (and with it layout) can be many input events
  away. `set_scroll_offset` and writes to an offset cell from outside still take effect at the
  next layout.

- The on-screen keyboard's keys show their letters again: it paints after the widget tree with a
  context that has no font (every widget scopes its font to its own save/restore, and a GPU frame
  starts with none), so every text label drew nothing while the shapes and glyph keys showed. The
  labels now use the app's UI font (`font_settings::set_system_font`) and are centred on their
  measured width.

- The web keyboard bridge delivers the keyup of every key whose keydown it delivered, even when
  the keyup targets a DOM editor or focus left the canvas in between, so no key stays held in the
  app.

### Changed

- `logical_root_transform` and `Widget::paint_global_overlay` document where a widget records
  its app-absolute position for use at event time: in `paint_global_overlay`, which runs every
  painted frame on the App's own context. `paint` is skipped while a cached retained layer of the
  widget or an ancestor (a floating `Window`) is clean, also after the window moved, so a
  position taken there goes stale; a widget recording in `paint` moves the recording to
  `paint_global_overlay` (0.5.18).

- **Breaking for apps that build agg-gui with `default-features = false` and draw SVG text:** SVG
  `<text>` is drawn only with the new `svg-text` feature, which is a default feature. Such an app
  (agg-gui-wgpu, agg-gui-shell and the other workspace crates that turn the defaults off leave it
  off) now gets an SVG's text skipped while the rest of the SVG draws, and
  `SvgParseOptions::with_fontdb` and `svg_fontdb_from_font_data` no longer exist for it. To keep
  SVG text, add `features = ["svg-text"]` to its agg-gui dependency. Apps on the default features
  see no change. Without the feature, `SvgParseOptions::with_font_family` stays and has no effect,
  and usvg is built with only its `svgz` feature, which leaves out usvg's text layout and its font
  stack, fontdb, harfrust, skrifa and read-fonts (about 1.1 MB of a wasm's code); usvg's `writer`
  came with text, so a crate writing SVG through usvg enables it on its own usvg dependency
  (0.5.12).

- The mouse wheel outside a modal that answers `Widget::modal_hover_passes_outside` reaches the
  widget under the pointer, as its hover does, so a list beside a light-dismiss panel scrolls and a
  view beside it zooms. The wheel used to go to the modal, which ignored it outside itself, so it
  was lost. Inside the modal, and anywhere while a modal that keeps the default (a dialog over a
  backdrop) is up, the wheel goes to the modal as before (0.5.8).

- In the browser, `clipboard::set_image_rgba` puts the picture on the user's clipboard: it is
  encoded as PNG and written with `navigator.clipboard.write` (a `ClipboardItem` built inside the
  call, so Safari accepts it from a click or menu handler), and returns `true` once that write is
  started. A refused write is logged to the console. The page also keeps the picture, so its own
  paste right after gets it back (`get_image_rgba`, `has_image`) until a later copy replaces it.
  `MarkdownView`'s Copy Image and `screenshot::copy_rgba_to_clipboard` now work on the web through
  it (0.5.6).

- A showing `ModalSheet` offers a key nothing focused took to its own content's
  `on_unconsumed_key` (topmost first) before its default / cancel actions, and swallows only what
  the content leaves, so a dialog page hears its accelerators (F5) whether its field, nothing, or
  another widget has the keyboard. Nothing behind the sheet hears the key, as before. A
  `with_key_passthrough` sheet makes no offer of its own: the app's tree-wide pass that follows
  reaches its content, once (0.5.5).

- A long press in a `TextField` or `TextArea` selects text (see Added) instead of opening the
  right-click menu; a right click still opens it.

- `TOUCH_SCROLL_THRESHOLD`, the finger's tap tolerance, is 10 points (was 8). It is also the long
  press's slop, so a held finger that drifts never starts a scroll; a tap may now wobble 10 points.

- The rich editor's formatting toolbar draws vector icons (`toolbar_icons`) instead of Font Awesome
  glyphs: one stroke thickness for the whole set, every straight edge on a whole device pixel at
  1x, 1.5x and 2x.  `MarkdownFormatButtonKind::icon` still names the Font Awesome glyph, for
  callers that want it, but the toolbar no longer draws it; `ICON_DESIGN_SIZE` is now the icon
  box (16).  New `Button::with_icon_painter` draws an icon with a closure.

- **Breaking for apps whose pictures use other formats:** `image` is built with only the picture
  formats a web page shows (PNG, JPEG, GIF, WebP, BMP, ICO), which is what Markdown images,
  pictures inside SVGs and animated GIFs decode. The other formats `image` decodes by default
  (TIFF, OpenEXR, HDR, PNM, TGA, DDS, farbfeld, QOI) are the new opt-in `image-extra-formats`
  feature (not a default feature, so it applies with or without `default-features = false`); an
  app that shows such pictures must enable it. Together with image's multi-threaded JPEG decoder
  they were about 1 MB of a wasm.

- The tumble cube's face labels take their font from the caller when no system font is installed:
  `TumbleCube::new_with_label_font`, `CubeFaces::with_label_font` and
  `face_textures::get_face_image_with_font` (and `bundled_label_font`, the Noto Sans that
  `TumbleCube::new` keeps using). An app that passes its own font does not link Noto Sans.

- `LineBox::EmSnapped` (`Label`, `TextField`) snaps on the effective scale (device scale times the
  Text Size multiplier) instead of the device scale alone.  The toolbar's pixel grid and em-box
  icons do the same.

- The software `GfxCtx::fill_text` outline path snaps a hinted baseline to a device pixel row, not
  a logical unit: at 2x a baseline of 3.5 units is device row 7 (as a coverage-mask composite
  puts it), no longer row 8.  A backbuffered `Label` now lands on the same row as direct text.

- The wgpu backend's tessellated-outline text path (`fill_text` on a backend without a coverage-mask
  composite; the wgpu backend always has one, so it is driven directly in tests) snaps a hinted
  baseline to a device pixel row, as the software outline fill and the coverage-mask path do, not
  to a logical unit: at 1.5x a baseline of 10.5 units is device row 16, no longer row 16.5.
  `text::device_baseline_snap` is now public for this. A rotated or sheared transform keeps the
  logical-unit snap.

- `lcd_coverage::collapse_lcd_pixel` (and so `LcdBuffer::to_rgba8_top_down_collapsed` and the
  default `DrawCtx::draw_lcd_backbuffer_arc`) collapses to the ink's own straight colour
  (`c_i / a_i`) at the Rec.709-weighted alpha, instead of dividing the colour plane by that alpha.
  Non-black text no longer keeps each channel's own coverage through the collapse (a 0.2-gray
  label showed a channel spread of 29 inside a layer, black showed none), and the alpha lift for
  light ink is gone. Luminance over a neutral destination is unchanged. A channel with less than
  `LCD_COLLAPSE_CONFIDENT_ALPHA` of alpha blends toward the pixel's weighted mean colour.

- `font_settings::lcd_enabled()` no longer refuses LCD subpixel text above an effective scale of
  1.25: an explicit `set_lcd_enabled(true)` is honoured at every scale (a 150% ClearType laptop
  gets subpixel text, as in agg-sharp).  The 1.25 threshold remains only as the *default* when
  nothing was pinned (`font_settings::LCD_DEFAULT_MAX_SCALE`), since a platform without display
  detection cannot tell a striped LCD from a Retina panel.  The opaque-destination rule and the
  collapse of LCD coverage over transparent pixels are unchanged.

### Added

- `SliderStyle::full_length_track` (default `false`) draws a `Slider`'s rail as agg-sharp's
  `SlideView` does: across the whole length the thumb occupies, so the thumb sits flush with the
  rail's ends at the minimum and maximum and its centre travels the drawn rail less one thumb
  width.  The thumb's travel and the pointer mapping are unchanged; the trailing fill starts at
  the rail's start.  Horizontal and vertical sliders both honour it.

- `Slider::set_style` and `Slider::set_trailing_fill` restyle a live slider in place (each
  requests a redraw when it changes something), with `Slider::trailing_fill` to read the flag
  back; the consuming `with_style` / `with_trailing_fill` builders are unchanged.

- `LineBox::EmSnapped`: agg-sharp's `TextWidget` line box under `DefaultEnforceIntegerBounds = true`.
  A `Label` is `Floor(bottom)` to `Ceiling(top)` device pixels tall (one em, its bottom
  `LineBoxBottomInPixels` below the baseline) with its width `Ceiling`'d, and a `TextField` is that
  line plus its insets; the text sits on the box's baseline (`-Floor(bottom)` above its bottom).
  The rule is public as `text::snapped_line_box` / `snapped_text_width`. Opt-in; `Em` and
  `Standard` are unchanged.
- `TextField::with_enabled`, `with_enabled_cell`, `set_enabled` and the `Widget` enabled hooks: a
  disabled field takes neither focus nor input and draws its hint faded to alpha 50 of 255, as
  agg-sharp's disabled `ThemedTextEditWidget` does.
- `TextArea::with_enabled`, `with_enabled_cell`, `set_enabled` and the `Widget` enabled hooks, as
  `TextField`'s: a disabled area takes neither focus nor input and draws its hint faded to alpha 50
  of 255; an area an owner's cell disables while focused releases focus at the next layout.

- A widget hosted in a popup-menu row shows its `tooltip_text` on hover, as a text row shows
  its `MenuItem::tooltip` (the deepest tipped widget under the pointer wins).

- `MenuItem::keyboard_focusable` lets Up / Down reach a `widget_row`: the widget gets
  `Event::FocusGained` / `FocusLost` as the highlight arrives and leaves, and Left, Right, Enter
  and Space go to its `on_event` first (`MenuWidgetRow::keyboard_focus`).

- `MenuStyle` covers the rest of agg-sharp's `PopupMenu` chrome, all
  defaulting to the existing look: `separator: MenuSeparatorStyle`
  (`line_height`, `margin_y`, `inset_x`, `color`; agg-sharp's
  `CreateSeparator` is 1 / 1 / 8 in its theme's `RowBorder`),
  `submenu_arrow: SubmenuArrow` (`Chevron` or agg-sharp's `FilledTriangle`,
  with `paint::submenu_triangle_points` / `paint_submenu_arrow` /
  `paint_separator_styled`) and `window_margin` (gap kept from the window
  edge, `0.0` flush).  `MenuMetrics` gains `window_margin`;
  `geometry::metrics_with_style` and `PopupMenuState::set_separator_height` /
  `set_window_margin` carry the layout values.

- Finger drags decide what they are, as agg-sharp's `TouchPressDeferral`
  does: a drag past the tap tolerance pans the nearest `ScrollView` that can
  scroll along the drag (`touch_pan_travel()` reports the finger's travel
  while its middle press is dispatched); a drag no `ScrollView` takes is the
  widget's own left drag, pressed where the finger went down and ended with
  `Event::MouseCaptureLost` (new `EmuCmd::CancelPress`), so it never clicks.
  A press on a visible scroll bar is the bar's drag; a faded-out floating bar
  is panned over, and a floating bar shows while a finger pans
  (`ScrollbarAxis::touch_panning`, read through `scroll_bar_properties()`'s
  `fade_target`).
  A second finger landing during a widget's own drag (or after a dropped
  release) cancels that press.

- Popups close when the window deactivates, as agg-sharp's `PopupMenu` and
  `PopupWidget` close on `SystemWindow.Deactivated`: `PopupMenuState` closes
  on `Event::WindowDeactivated` and answers `MenuResponse::Closed` (so
  `MenuBar` drop-downs, text and markdown context menus and every other
  `PopupMenu` host that forwards events tear down as for any dismissal), as
  do `ComboBox`'s list and `ColorPicker`'s popup panel (keeping the working
  colour, as clicking away does). `Popup::on_window_deactivated()` closes a
  `Popup` controller for its host unless it is `IgnoreClicks` (C#'s
  `AlwaysKeepOpen`). Text suggestion lists stay open, as agg-sharp's do.
- Drag widgets end their drag on `Event::MouseCaptureLost` (the window
  deactivated mid-drag) where it was, as if released there: `Splitter`,
  `ScrollView` thumb and middle-button drags, `Window` title-bar moves and
  edge resizes (clearing snap guides), `Resize`, `DragValue` (a press that
  never became a drag does not enter edit mode), `TextField` and `TextArea`
  selection drags (a pending click-to-select-all is dropped), `MarkdownView`
  selection and code-block scroll-bar drags, and `ComboBox` list scroll-bar
  drags. Before, each kept dragging until its next `MouseUp`.
- Parent-first event preview: `Widget::preview_event(&mut self, &Event) ->
  EventResult` (default `Ignored`). Routed dispatch (`dispatch_event`,
  `dispatch_event_dyn`, and so every `App` pointer and key path) calls it on
  every ancestor of the target, root first, in the ancestor's local
  coordinates, before the target's `on_event` and the bubble. A container can
  react to a press anywhere inside it (select or raise itself) while the
  slider or text field under the pointer still gets the press, as agg-sharp's
  `MouseDown` fires on every widget under the pointer. A consuming preview
  intercepts the event: nothing below it previews and no `on_event` runs.
- An enabled state for `ToggleSwitch`: `ToggleSwitch::with_enabled_fn(|| ...)`
  (the `Button` / `ComboBox` convention). While the predicate is `false`,
  `is_enabled()` and `is_focusable()` are false, pointer and keyboard input
  are ignored (hover and press state are dropped), and the switch paints as
  agg-sharp's `SelectionControlStyle.DrawSwitch` does when disabled: bar and
  knob at `TOGGLE_DISABLED_OPACITY` (0.4) of their alpha, no hover tint, no
  press ripple. `ToggleSwitchStyle::disabled_color` selects MatterCAD's
  `RoundedToggleSwitch` disabled look instead: a 1 px bar outline and a filled
  knob, both in that colour.
- An enabled state for `ComboBox`: `ComboBox::with_enabled_fn(|| ...)` (the
  same live-predicate convention as `Button` and `SegmentedControl`). While
  the predicate is `false`, `is_enabled()` and `is_focusable()` are false, the
  combo refuses to open, drops pointer and keyboard input, holds no modal, and
  closes its list if it was open. It paints as agg-sharp's `DropDownList`
  does: outline at alpha 30, closed label and arrow at alpha 50, fill
  unchanged, overridable with `ComboBox::with_disabled_style(
  ComboBoxDisabledStyle { border_alpha, label_alpha })`.
- Window activation (agg-sharp's `SystemWindow.Deactivated`):
  `App::on_window_deactivated` / `App::on_window_activated` send
  `Event::WindowDeactivated` / `Event::WindowActivated` to every widget, once
  per change, and `agg_gui::window_is_active()` (also
  `App::window_is_active()`) reports the state. Deactivation leaves keyboard
  focus alone (no `FocusLost`). A widget holding pointer capture first gets
  the new `Event::MouseCaptureLost` and the capture is cleared: the release of
  its press goes to the app the user switched to, so before this the drag kept
  following the pointer, button up, until the next click. No `MouseUp` is made
  up, so a pressed button does not click. `Slider` ends such a drag with its
  one `on_release`, as it does for focus loss. Shells forward
  `ForwarderEvent::WindowActivated` / `WindowDeactivated` (which also clears
  the forwarder's held buttons): `agg-gui-shell` from winit's
  `WindowEvent::Focused`, `agg-gui-web-shell` from the page's `focus` / `blur`.
  Both are platform input, dropped while an automation run has real input
  off. `HeadlessWindow::on_deactivated` / `on_activated` simulate them. Code
  matching `Event` or `ForwarderEvent` exhaustively needs arms for the new
  variants.

- Caret suggestions for `TextField` (agg-sharp's `TextSuggestionController`):
  `TextField::with_text_suggestions(TextSuggestionController::new(provider))`
  shows a provider's `TextSuggestionList` below the word being typed. Up /
  Down move the highlight (wrapping), PageUp / PageDown page it, Enter or Tab
  accept (replacing the list's span as one undo step), Escape closes, a click
  on a row accepts, the wheel scrolls the rows, Ctrl+Space asks on demand;
  focus never leaves the field. `with_font`, `with_background_color` and
  `with_highlight_color` set the list's look (defaults: the field's font,
  `Visuals::bg_color`, the accent at alpha 128). Offsets are UTF-8 bytes.
  Also `TextField::replace_range` (one undo step; none for a no-op; skips
  read-only fields; normalizes line endings and applies the char filter) and
  `TextField::line_bounds_at`, and `Widget::on_ancestor_scrolled` (default
  no-op), which a `ScrollView` delivers to its subtree when it scrolls while a
  suggestion list is open, so the list closes instead of floating.

- `clipboard::has_image()`: whether the clipboard holds a picture, without
  copying or decoding it (for a menu that enables "Paste picture" as it opens).
  macOS asks the pasteboard for TIFF and Windows for "PNG" / `CF_DIBV5`
  (`objc2-app-kit` / `clipboard-win`, the crates arboard already links, now
  direct optional dependencies of the `clipboard` feature); Linux has no
  arboard format query, so there it reads the picture. The in-process,
  simulated and browser clipboards answer from what they hold.

- `Color::to_rgba8` is public: the 8-bit conversion the software renderer
  blends with, so a GPU backend can quantise a colour the same way.

- `text::VerticalMetrics` and `Font::with_vertical_metrics`: an opt-in,
  per-font override of the ascent, descent, line gap and cap height (font
  units) a face reports. Everything that centres or baselines text with that
  font follows it (`ascender_px` / `descender_px` / `line_height_px`, so
  `TextMetrics` and every `DrawCtx::measure_text`: `Label`, `Button`,
  `TextField`, the line boxes and the ellipsized paths). Lets an app place a
  face where another renderer placed it (agg-sharp's Liberation Sans 1.07 SVG
  metrics on the 2.x outlines). `Font::vertical_metrics` reports the metrics
  in force and `Font::cap_height_px` the cap height (OS/2 `sCapHeight` when
  not overridden). `Font::ink_extent_px` is how far the ink can reach: the
  larger of the override and the face's own ascender and descender. `Label`
  reaches its clip and backbuffer that far, so an override tighter than the
  glyphs (an em-high span, whose descenders hang below its descent) never cuts
  them off. Fonts without an override are unchanged.

- `lcd_display_detection`: agg-sharp's `LcdDisplayDetection`, the policy that
  picks a default for LCD subpixel text from what the OS reports about the
  display (`LcdDisplayEnvironment`: font smoothing on, ClearType style, RGB
  stripes, local session, upright display). `is_subpixel_appropriate` decides
  from the facts; `is_subpixel_appropriate_for` asks an
  `LcdDisplayEnvironmentProvider`, and no provider or one that cannot read the
  display means grayscale. agg-sharp's 9 `LcdDisplayDetectionTests` are ported.

- Popup menu styling: `MenuStyle` gains `row_h` (item row height,
  touch-floored), `shadow` (drop shadow on/off), `background` /
  `border_color` (panel fill and outline, `None` = theme colours),
  `border_width` (`0.0` = no outline), `width` / `min_width` (fixed or
  content-fitted width and its floor) and `shortcut_format`
  (`ShortcutFormat::Platform`, today's `⌘X` on macOS / `Ctrl+X` elsewhere, or
  `ShortcutFormat::Plain`, `Ctrl+X` everywhere as agg-sharp shows it).
  `set_menu_style` / `current_menu_style` / `reset_menu_style` install a
  thread-local default every `PopupMenu` created afterwards starts from
  (context menus, menu bars, the text-editing menus); `PopupMenu::with_style`
  / `set_style` restyle one popup. Defaults are unchanged. `MenuStyle` is now
  `Copy + Debug + PartialEq`; `FitMeasure` gained a `shortcut_format` field.

- File drag-and-drop beyond native path drops. `Event::FileDataDropped
  { pos, files: Vec<DroppedFileData> }` carries dropped files as name + bytes
  (`DroppedFileData`, bytes shared through an `Arc<[u8]>`) for the browser,
  which never reveals paths; native shells keep sending `Event::FileDropped`.
  `Event::FileDragHover { pos, paths }` reports a file drag over the window
  (paths where the platform reveals them, empty in the browser) and
  `Event::FileDragLeave` ends it — delivered to every widget, once per drag,
  when the drag leaves, is cancelled or ends in a drop (then before the drop
  event). Hovers and byte drops route like `FileDropped`: the widget under
  `pos` (local coordinates), then the rest of the tree if that path ignored
  it. Entry points: `App::on_file_data_dropped`, `App::on_file_drag_hover`,
  `App::on_file_drag_leave`, `App::file_drag_active`. Code that matches
  `Event` exhaustively needs arms for the three new variants.

- Pointer enter/leave for every widget on the hovered chain:
  `Event::MouseEnter` / `Event::MouseLeave` (agg-sharp's `MouseEnterBounds` /
  `MouseLeaveBounds`). Whenever the pointer moves, `App` sends `MouseLeave` to
  each widget that is no longer under it (deepest first) and `MouseEnter` to
  each that now is (shallowest first) — the root and every ancestor of the
  hit widget, not just the deepest — before the `MouseMove` is dispatched,
  so a composite whose child handles the moves (a wrapper around a
  `TextField`, a tab strip) still learns the pointer arrived and left. They
  are delivered directly (no bubbling); returning `Consumed` only schedules a
  repaint. While pointer capture holds, the captured widget's ancestors stay
  entered and only the captured widget leaves and re-enters as the pointer
  crosses it; the rest settles when capture ends. Leaving the window sends
  `MouseLeave` up the whole chain. Who handles `MouseMove`, and the
  `(-1, -1)` hover-clear move, are unchanged; widgets that ignore unknown
  events need no change (code matching `Event` exhaustively must add the two
  variants).
- Widget code can clear keyboard focus: `focus::request_blur()` clears it
  whatever holds it; `focus::release_focus(id)` clears it only if the widget
  whose `focus_id` is `id` still holds it (a no-op otherwise, so a stale
  release never steals focus from another widget). Both are serviced on the
  next `App::layout` like `request_focus`: the widget that had focus gets
  `FocusLost`, and later keys take the unconsumed-key path. The latest of
  `request_focus` / `request_blur` wins; `release_focus` cancels only a
  pending `request_focus` for its own id. Lower level:
  `focus::BlurRequest::{Any, Owner(id)}`, `take_blur_request`,
  `clear_blur_request`.
- Adjustable floor for content-fitted popups: `PopupMenu::with_min_width` /
  `set_min_width(f64)`, `MenuBar::with_menu_min_width(f64)`, and the lower-level
  `PopupMenuState::set_min_width` / `min_width` and
  `FitMeasure::popup_width_with_min`. The default stays
  `fit_width::FIT_MIN_W` (156 px), so existing menus are unchanged; `0.0`
  drops the floor so each `MenuWidth::FitContent` panel is exactly its widest
  row rounded up (agg-sharp menus that reset `row.MinimumSize` to `(0, …)`).
  The value is desktop logical px, touch-grown like the default, and applies
  to the root and every submenu alike. It has no effect on `MenuWidth::Fixed`.
- Content-fitted popup menus: `MenuWidth::{Fixed, FitContent}` (re-exported
  from `widgets::menu`). `PopupMenu::with_width` / `set_width` and
  `MenuBar::with_menu_width` opt in; with `FitContent` each popup level (root
  and every cascaded submenu) is as wide as its widest row's natural width —
  label from `MenuStyle::label_x`, the shortcut `fit_width::SHORTCUT_GAP`
  (20 px) after it, then `MenuStyle::shortcut_right` — rounded up to a whole
  px and floored at `fit_width::FIT_MIN_W` (156 px, agg-sharp's 150 px row
  minimum plus its 3 px row inset each side; touch-grown with the other
  metrics). Rows are measured exactly as their `Label`s lay out (system font
  override and font-size scale included). `PopupMenu::set_measure_font` gives
  a fitted popup its font before the first paint so early events hit-test
  the fitted panel; `paint` refreshes it every frame. Lower-level pieces:
  `PopupMenuState::set_width` / `width` / `set_fit_measure`, `FitMeasure`, and
  `geometry::stack_layout_with_width`. `MenuWidth::Fixed` stays the default,
  so existing menus keep their width.

- `Button::with_focus_on_click(bool)` — opt a button out of click-to-focus.
  With `false`, a click still fires `on_click` but clears keyboard focus
  instead of taking it, so a following Space / Enter reaches the
  unconsumed-key / global key handling rather than re-clicking the button
  (toolbar buttons). Tab traversal and programmatic focus still focus the
  button, and Space / Enter activate it when focused that way. Backed by the
  new `WidgetBase::focus_on_click` field (default `true`), which the `App`'s
  click-to-focus rule reads for any widget embedding a `WidgetBase`.
  Default behaviour is unchanged.

- `animation::request_layout()` — ask for another layout *and* paint pass.
  Unlike `request_draw`, the request survives `App::paint`'s
  `clear_draw_request()` and is consumed only at the start of `App::layout`,
  so a widget calling it from `layout` (or `paint`) gets one more laid-out
  frame. `animation::wants_draw()` stays `true` while it is pending;
  `animation::layout_requested()` peeks it and
  `animation::take_layout_request()` consumes it. `request_draw` is unchanged.

- `ComboBox::with_style(ComboBoxStyle)` — optional per-instance overrides for
  the closed box: `fill`, `border`, `hover_fill`, `radius` and `height`
  (`height` also drives hit-testing and where the popup attaches). Every
  field defaults to `None`, which keeps the existing `Visuals`-driven look.
  `ComboBox::style()` reads it back.
- `Slider::with_style(SliderStyle)` — optional per-instance `track` color,
  `track_radius` and `thumb` color (a thumb override applies in every
  interaction state). `None` fields keep the current appearance.
  `Slider::style()` reads it back.

- `widget::visible_root_rect(viewport)` (also re-exported at the crate root):
  the on-screen part of root logical space — `(0, −lift, w, h)` while the
  on-screen keyboard lifts the tree, `(0, 0, w, h)` otherwise. Clamp or flip
  a root-space rect against it to keep it on screen. Also
  `widgets::popup::clamp_rect_in(rect, bounds)`, `clamp_rect` for arbitrary
  bounds (`clamp_rect` itself is unchanged).

### Changed

- `TOUCH_SCROLL_THRESHOLD` is 8 logical points (times `device_scale()`), not
  8 physical pixels, so finger jitter on a dense phone stays a tap.
- **Native clipboard requires an opt-in.** With the `clipboard` feature, the
  `clipboard` functions (and `screenshot::copy_rgba_to_clipboard`) now use a
  process-wide in-process clipboard (text or a picture, holding one clears
  the other) until the app calls `clipboard::use_system_clipboard()`, so a
  test binary that links the feature, often only through Cargo feature
  unification, no longer overwrites the developer's real clipboard.
  `agg-gui-shell`'s `run` opts in, so shell-based apps need no change; an app
  with its own event loop calls `use_system_clipboard()` at startup. After the
  opt-in one `arboard` connection is kept for the life of the process instead
  of being made and dropped on every call (on X11 that dropped connection
  stopped serving the copied text, and each drop could block);
  `clipboard::release_system_clipboard()` closes it at shutdown, handing the
  contents to the clipboard manager. `clipboard::simulate()` still takes
  precedence, builds without the feature still have no native clipboard, and
  the browser keeps its page-event bridge.

- A press outside an open popup menu closes it and goes no further, as native
  Mac and Windows menus behave: the widget under the press sees neither the
  press nor its release, and takes no focus from it. Menu-bar menus, the
  text-editing and markdown context menus and their submenus already worked
  this way; the `ComboBox` drop-down now does too (while open it is modal,
  `has_active_modal`, so the press that closes it and its release stay with
  the combo, and a right or middle press outside closes it as well). A press
  on the combo's own box still just toggles it closed. A `PopupMenu` host
  gets the same rule by claiming the pointer while the menu is open
  (`popup_local.rs` documents the contract). No API changes, but this is a
  behaviour break for apps that relied on the press that closes a drop-down
  also acting on the widget beneath: that now takes a second click. Pinned
  by `menu/widget/tests_conformance.rs` (agg-sharp
  `PopupMenuConformanceTests`, with
  `AnOutsidePressBothDismissesTheMenuAndReachesTheWidgetBeneath` converted).

- `logical_root_transform(ctx)` now also takes out the on-screen keyboard's
  lift, so it is the paint-time twin of `event_root_transform`. Layout,
  `current_mouse_world`, `PopupMenu` root coordinates and the overlay / popup
  request queues all share this unlifted root logical space, and `App`
  applies the lift once, at paint (to the tree and the queue drains alike).
  Root-space viewport clamps — tooltips, the `ComboBox` popup, the
  `ColorPicker` popup, modal `Window`s, `PopupMenu` and `Popup` — clamp
  against `visible_root_rect`, so they keep things on screen. At lift 0
  nothing changes.

- `Tween::tick` now requests its in-flight frames with the tag
  `"animation.tween"`, so the drained provenance trace and `draw_trace_log`
  name a running tween instead of an anonymous or `"untagged"` request.
  `request_layout` likewise now logs its `"animation.request_layout"` tag to
  `draw_trace_log` instead of `"untagged"`. Behaviour is otherwise unchanged.

### Fixed

- A `TextArea` laid out twice before it paints (a host that measures its field, then sizes it)
  keeps the invalidation the first layout made: the second layout used to clear it, so the cached
  bitmap kept showing the hint and typed text never drew.
- Removing the focused, hovered or pointer-captured widget (or an ancestor of
  it) from the tree no longer panics. `App` drops a stored focus, hover or
  capture path that no longer names a widget when it re-resolves its paths
  (after every layout and at each input entry point): focus clears (the
  dropped widget gets no `FocusLost`, and the on-screen keyboard and its lift
  let go), and hover and capture fall back to what the pointer is over, with
  no hover-clear sent to the parent in the dropped widget's place.
  `focused_widget_type_name`, `focused_is_text_input` and every other path
  lookup answer "no widget" for a stale path instead of indexing out of
  bounds.

- A modal dialog too tall to both clear the on-screen keyboard and keep its
  top on screen no longer drifts down every frame while a field inside it has
  focus. The modal viewport clamp pulled the dialog back on screen, the field
  dropped behind the keyboard, the keyboard lift rose to follow, and the two
  ratcheted against each other. While the lift exists to show a focused field
  inside a modal, that modal's vertical viewport clamp now stands down: the
  field being typed in stays visible above the keyboard, the dialog keeps its
  position, the lift settles within the slide, and the dialog's top may sit
  above the screen until the keyboard is dismissed. Other modals clamp as
  before.

- A `MenuBar` dropdown offers its rows' `MenuItem::tooltip`s wherever the bar
  sits. The row-tip hit test read the root pointer against the popup's
  layouts, but `MenuBar` runs its popup in the bar's local space, so a bar
  away from the root origin (a menu bar at the top of the window) never
  offered a tip. The pointer is now mapped through the inverse of the paint
  ctx's `logical_root_transform`, so the hit test lands in whatever space the
  host painted the menu in, with or without the keyboard lift or a scale.

- The `PerformanceView` sparkline plots longer frames higher, so spikes read
  as peaks (it mapped samples Y-down in the Y-up context), and its 16.7 ms
  budget line sits at the top of the strip while every frame is under budget.

- Popup menu keyboard navigation follows agg-sharp's `PopupMenu.OnKeyDown`:
  Right, Enter or Space on a submenu row opens it with no row highlighted, so
  the next Up / Down starts inside it (also after a hover opened it); Left
  closes only the deepest submenu and highlights its opener, and in a top-level
  menu leaves the highlight where it is.

- `DragValue::on_change` fires only when the value actually changes, as
  agg-sharp's `DragValue.Value` setter raises `ValueChanged`: a drag step that
  snaps back to the same value, or committing an edit whose text is unchanged
  or does not parse, reports nothing. A bound value cell changed by something
  else while the field is being edited replaces the stale edit text, and
  committing no longer writes the old text back over it (egui #8403).

- A content-fitted child (a `FlexColumn` with `fit_width` or no flex rows)
  keeps its rows inside its own box. `AbsoluteLayout` lays a child out again
  whenever its final box differs from the space it was measured in (it used
  to compare with the size the child reported, so a fitted column kept rows
  placed from the top of, and centred in, the larger offered space), and
  `FlexColumn` lays a child out again at its final width when that differs
  from the slot (a centred or fit-width child). The `Widget::layout` docs
  state the contract.

- `ColorPicker` no longer paints its "No Color (Pass Through)" checkbox over
  the swatch while the panel is closed; the panel's sub-widgets paint only
  with the open panel (and no longer twice in the inline panel).

- `MenuBar` paints its background over its laid-out bounds instead of
  re-reading `effective_metrics().bar_h` at paint time, so an input-profile
  or touch-latch flip between layout and paint no longer fills a strip of the
  wrong height for a frame (and the fill always covers the bounds, as the
  `LcdCoverage` backbuffer mode requires).

- The text context-menu tests (`TextContextMenu`, `TextField`, `TextArea`,
  rich-text editor) that click popup rows hold `profile_test_lock()` and pin
  `InputProfile::Desktop`, so a sibling test flipping the profile to touch
  can no longer move a row out from under the click.

- Pointer capture, hover, focus and gesture capture now follow their widget
  when a parent reorders its children. `App` stored them as child-index
  paths, so a container that moved children during a drag (a tab strip
  reordering the dragged tab past its neighbours) sent the rest of the drag,
  including the release, to whichever widget took the old index. Each stored
  path is now anchored to the identities of the widgets along it (their heap
  addresses, which a `Vec<Box<dyn Widget>>` reorder never changes) and
  re-resolved after every layout pass and at the start of each input entry
  point. No API change: containers may reorder `children` at any time
  (in `layout`, in `on_event`, or through `App::root_mut`).

- `TextField` with `select_all_on_focus`: the click that focuses the field now
  selects all of its text on release, so typing replaces the value instead of
  inserting at the click point (previously the focusing click's caret
  placement cleared the focus selection, turning "20" into "2030" when typing
  "30"). A drag during that click selects the dragged range instead, and
  later clicks position the caret as before. Tab focus still selects all
  immediately. Matches agg-sharp `InternalTextEditWidget`.
- Software rendering of paths that run far off screen no longer costs time
  proportional to their length. `GfxCtx` fills and strokes, `fill_text_gsv`
  and the LCD coverage mask now also clip in AGG's cell rasterizer
  (`RasterizerScanlineAa::clip_box`, set to the active scissor intersected
  with the target plus a 1 px margin), not only at the renderer. A 1 px
  stroke from (−200000, −20000) to (40000, −4000) on a 1300×800 buffer drops
  from ~6 ms to ~0.14 ms per frame (release build), the cost of an empty
  frame. Paths inside the clip render bit-for-bit as
  before; edges that cross it can differ by one unit in a channel, since
  AGG restarts them at the clip boundary on its 1/256-pixel grid.

- While the on-screen keyboard lifts the tree: the open `ComboBox` popup and
  widget-anchored tooltips no longer paint one lift too high; the
  `InspectorPanel` hover highlight lands on its widget; a nested modal
  `Window` snaps (and registers its snap target) without carrying the lift;
  `PopupMenu` row tooltips show for the hovered row; the `ColorPicker` popup
  places itself the same way when it opens as when it paints; and tooltips
  flip and clamp against the on-screen viewport rather than root space.

## [0.5.1] - 2026-09-28

### Added

- `DrawCtx::clip_path` — intersect the clip with the current path
  (anti-aliased) until the matching `restore()`; `DrawCtx::supports_clip_path`
  reports whether a backend implements it. The software `GfxCtx` rasterises an
  8-bit coverage mask applied when the clip layer pops.
- `DrawCtx::ellipse` — trait default built from cubic Béziers, with canvas-2D
  angle semantics (`draw_ctx::defaults::ellipse_ops` / `EllipseOp`).
- `animation::clear_immediate_draw_request` — clears only the immediate draw
  flag, leaving scheduled deadlines and pending cross-thread async wakeups in
  place. For a host whose surface refused a frame: the frame never reaches
  `App::paint`, so the flag would otherwise stay set and keep a reactive host
  polling.

### Changed

- `wheel::WheelNormalizer` no longer banks sub-notch travel: fractional
  deltas pass straight through (a trackpad on the web scrolled in 40 px jumps;
  now it is continuous, matching the native shell), while a classic wheel
  still arrives as whole notches. It is now a stateless unit struct;
  `WheelNormalizer::reset` is kept as a no-op so 0.5.0 callers still
  compile, and will be removed in 0.6.
- `DrawCtx::draw_image_rgba_corners` documents that corner quads are always
  sampled with linear filtering.

### Fixed

- A cross-thread async wakeup (`signal_async_state_change`) that landed between
  the host's last `wants_draw()` and `App::paint` was silently dropped — no
  dirty walk, no retained-cache invalidation, no further draw.
  `clear_draw_request` now pumps pending wakeups into the epochs before
  clearing, and `App::paint` requests one follow-up draw when a signal arrived
  after layout, so the next frame re-lays-out (larsbrubaker/agg-gui#6).

## [0.5.0] - 2026-08-25

### Added

- **Touch and multi-touch.** Multi-touch gestures route as captured events with
  a per-finger touch registry, and the web shell forwards browser touch events;
  the Lion demo gains pan. Device-tilt input (`agg_gui::tilt`) rides the same
  plumbing.
- **Gamepad support** — `agg_gui::gamepad` pad-state plumbing, polled through
  the Web Gamepad API in the browser shell.
- **Keyboard focus and window control.** `App::focus_first` seeds initial
  keyboard focus for canvas/game roots; app-requested fullscreen toggling is
  handled by both shells; `Window` gains a chromeless mode.
- **Widgets and editors.** `SegmentedControl` and `Spinner`; a segmented-strip
  enum editor for `property_row`; registered vector icons plus an `EnumIcons`
  strip; default/cancel actions; the node editor's inline value editing,
  interaction modes, animated fit-to-content, and `SplitterRatio`.
- `Font::with_tabular_digits` / `variant_with_tabular_digits` — shape with the
  OpenType `tnum` feature, sharing the face bytes with the source font.
- The shared scrollbar helpers (`ScrollbarAxis`, geometry, painter) are public
  so widgets that own their scroll offset can reuse them.
- `tree_inspector::find_widget_screen_rect` — absolute widget placement by id.
- An optional animation host waker so reactive hosts wake for async completions.

### Changed

- Wheel input normalizes DOM wheel deltas to notches; the web shell adopts it.
- `winit_adapter` round-trips unmapped named keys as `Key::Other` instead of
  dropping them.
- LCD backbuffer alpha collapses by Rec.709 weight.
- `Gutter` numbers soft-wrapped lines by their first visual row.
- `SegmentedControl` uses whole-pixel segment widths in equal-width mode.

### Fixed

- An active modal owns Enter/Escape — no root default/cancel dispatch behind it.
- Any non-left press dismisses an open menu.
- The post-layout keyboard lift is gated on `accepts_text_input`.
- LCD subpixel text inside opaque compositing layers renders correctly on the
  wgpu backend again.
