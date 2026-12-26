//! What a widget says of itself to assistive technology: [`AccessNode`] and
//! the small types in it, the actions it can be asked for, and [`AccessExt`],
//! with which an app names a widget.
//!
//! What it says of its text is in `access/text.rs`.
//!
//! These are plain values. Which widgets are asked, and what becomes of the
//! answers (names cleaned, disabled scopes applied), is `access/walk.rs`.

use super::text::AccessText;
use crate::geometry::Rect;
use crate::Widget;
use std::fmt;
use std::sync::Arc;

/// Names one reported node for as long as it is reported; never 0, and never
/// used again for another node of the same [`AccessTree`](super::AccessTree).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccessNodeId(pub(super) u64);

impl AccessNodeId {
    /// The number, to hand to a platform API.
    pub fn get(self) -> u64 {
        self.0
    }

    /// The id with this number, as a platform API hands it back; `None` for 0.
    pub fn from_raw(raw: u64) -> Option<Self> {
        (raw != 0).then_some(Self(raw))
    }
}

/// What kind of thing a node is, which decides how a screen reader announces
/// it and which commands it offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessRole {
    /// The app's window; the root of every tree.
    Window,
    /// A set of related things.
    Group,
    /// A dialog; see [`AccessNode::modal`].
    Dialog,
    /// Text that is read, not operated. One with no name is not reported.
    Label,
    Button,
    CheckBox,
    /// An on/off switch.
    Switch,
    RadioGroup,
    RadioButton,
    Slider,
    Link,
    ProgressBar,
    /// The row of titles that open an app's menus.
    MenuBar,
    /// An open menu, holding its items. An item that opens a further menu has
    /// that one below it while it is open.
    Menu,
    /// A row of a menu that does something, or a title in a menu bar. With
    /// [`AccessNode::popup`] it opens a menu.
    MenuItem,
    /// A menu row that is turned on and off; see [`AccessNode::toggled`].
    MenuItemCheckBox,
    /// A menu row of which one in a group is on; see [`AccessNode::toggled`].
    MenuItemRadio,
    /// A field showing one choice of a list it opens: the choice is its
    /// [`value`](AccessNode::value), what it is for its name.
    ComboBox,
    /// A list to choose from; it holds [`ListBoxOption`](Self::ListBoxOption)s.
    ListBox,
    /// One choice of a list box. Say whether it is chosen with
    /// [`AccessNode::selected`], not `toggled`, which hides its name on macOS.
    ListBoxOption,
    /// A list that is read, not chosen from; it holds
    /// [`ListItem`](Self::ListItem)s. Where items are selected it is a
    /// [`ListBox`](Self::ListBox).
    List,
    ListItem,
    /// Items that open to show more below them.
    Tree,
    /// One item of a tree. Give it [`AccessNode::selected`] when a click
    /// selects it: Windows offers no other way to click it.
    TreeItem,
    /// The tabs of a set of pages, holding [`Tab`](Self::Tab)s. The pages are
    /// beside it, not in it.
    TabList,
    /// A tab, a direct child of its [`TabList`](Self::TabList), which macOS
    /// asks for. Say whether its page is on show with
    /// [`AccessNode::selected`], and its [`position`](AccessNode::position).
    /// Put its close button beside it: a tab is one thing to press.
    Tab,
    /// A field of one line of text. Its text is its [`text`](AccessNode::text),
    /// not its `value`.
    TextInput,
    /// A field of many lines of text.
    MultilineTextInput,
    /// A field whose text is a secret. Every character reported must be a
    /// bullet ([`AccessMask`](super::AccessMask)), or none of the text is
    /// reported, and a `value` never is. While it shows its text it is a
    /// [`TextInput`](Self::TextInput).
    PasswordInput,
    /// A field for a number, which can also be stepped: give it its
    /// [`range`](AccessNode::range) besides its text.
    SpinButton,
    /// Rows of cells under column headers; it holds [`Row`](Self::Row)s.
    Table,
    /// A row of a table, holding its [`Cell`](Self::Cell)s, or the row of its
    /// [`ColumnHeader`](Self::ColumnHeader)s. Where rows are selected say so
    /// with [`AccessNode::selected`].
    Row,
    /// A cell of a table's row. What its column is called is its description.
    Cell,
    /// The title of a table's column.
    ColumnHeader,
    /// Something that takes the keyboard but does not say what it is.
    Unknown,
}

/// The state of something that is on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccessToggled {
    Off,
    On,
    /// Partly on: a checkbox over a set of which only some are on.
    Mixed,
}

/// A number the user reads or sets, and its limits.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessRange {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// How far one increment or decrement moves it, when it has steps.
    pub step: Option<f64>,
}

impl AccessRange {
    /// A range without steps.
    pub fn new(value: f64, min: f64, max: f64) -> Self {
        Self {
            value,
            min,
            max,
            step: None,
        }
    }

    pub fn with_step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }
}

/// What kind of thing a control opens over the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessPopup {
    Menu,
    ListBox,
}

/// Where an item is among its siblings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct AccessPosition {
    /// Its place, from 0; less than `count`.
    pub index: usize,
    /// How many there are. Platforms know one number for a whole container, so
    /// the items reported under one parent must agree on it, or none is told.
    pub count: usize,
}

impl AccessPosition {
    pub fn new(index: usize, count: usize) -> Self {
        Self { index, count }
    }
}

/// Something an assistive technology asks a node to do.
///
/// Its `Debug` leaves out the text of [`SetText`](Self::SetText), which may be
/// a password.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub enum AccessAction {
    /// What a click or Space does.
    Click,
    /// Take the keyboard focus.
    Focus,
    Increment,
    Decrement,
    /// Set [`AccessRange::value`].
    SetValue(f64),
    /// Open what it opens; see [`AccessNode::expanded`].
    Expand,
    /// Close what it opened.
    Collapse,
    /// Scroll until it can be seen.
    ScrollIntoView,
    /// Replace all the text by this, as selecting all and pasting does: through
    /// the same filters and limits, as one step to undo. Asked only of a node
    /// that reports its whole [`text`](AccessNode::text) and is not
    /// [`read_only`](AccessNode::read_only).
    SetText(String),
    /// Select from `anchor` to `caret`, the end the caret goes to, and scroll
    /// the caret into view. Both are byte offsets in the text the node reports,
    /// inside it and between two characters; for a masked text, offsets in the
    /// masked one ([`AccessMask::own_offset`](super::AccessMask::own_offset)).
    SetTextSelection {
        anchor: usize,
        caret: usize,
    },
}

impl fmt::Debug for AccessAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SetValue(value) => f.debug_tuple("SetValue").field(value).finish(),
            Self::SetText(_) => f.write_str("SetText(..)"),
            Self::SetTextSelection { anchor, caret } => f
                .debug_struct("SetTextSelection")
                .field("anchor", anchor)
                .field("caret", caret)
                .finish(),
            _ => self.kind().fmt(f),
        }
    }
}

impl AccessAction {
    /// Which action this is, without what it carries.
    pub fn kind(&self) -> AccessActionKind {
        match self {
            Self::Click => AccessActionKind::Click,
            Self::Focus => AccessActionKind::Focus,
            Self::Increment => AccessActionKind::Increment,
            Self::Decrement => AccessActionKind::Decrement,
            Self::SetValue(_) => AccessActionKind::SetValue,
            Self::Expand => AccessActionKind::Expand,
            Self::Collapse => AccessActionKind::Collapse,
            Self::ScrollIntoView => AccessActionKind::ScrollIntoView,
            Self::SetText(_) => AccessActionKind::SetText,
            Self::SetTextSelection { .. } => AccessActionKind::SetTextSelection,
        }
    }
}

/// An [`AccessAction`] without what it carries, for the set a node supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccessActionKind {
    Click,
    Focus,
    Increment,
    Decrement,
    SetValue,
    Expand,
    Collapse,
    ScrollIntoView,
    /// List it whenever the text can be edited; it is left out for a node that
    /// is read only or reports no text, or only a part.
    SetText,
    /// Works on a read-only text too. Left out for a node without a text.
    SetTextSelection,
}

/// What a widget says of itself. Build one with [`new`](Self::new) and the
/// `with_*` methods.
///
/// The same type carries the resolved answer in an
/// [`AccessSnapshotNode`](super::AccessSnapshotNode): there the name is final,
/// `disabled` and `actions` account for the scopes around the widget, and the
/// fields that only steer the walk (`bounds`, `children_folded`,
/// `name_from_descendants`, `virtual_children`, `active_child`, `text`) are at
/// their defaults.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessNode {
    pub role: AccessRole,
    /// What it is called. Icon characters in it are dropped.
    pub name: Option<String>,
    /// More about it, read after the name.
    pub description: Option<String>,
    /// Its value as text, when the text is not the name (a slider's "50 %").
    /// Never the contents of a password field.
    pub value: Option<String>,
    /// The text it holds and lets the user read by character, word and line. A
    /// node with one has no `value`. In a snapshot it is
    /// [`AccessSnapshotNode::text`](super::AccessSnapshotNode::text).
    pub text: Option<AccessText>,
    /// What an empty field shows in place of its text. Not its name: a client
    /// is told of it only while the text is empty.
    pub placeholder: Option<String>,
    /// Its value as a number.
    pub range: Option<AccessRange>,
    pub toggled: Option<AccessToggled>,
    /// It opens something (a menu, a list, the items below a tree item), and
    /// whether that is open now. List `Expand` while it is closed and
    /// `Collapse` while it is open, and `Click` too where a click does it:
    /// only Windows asks for the first two.
    pub expanded: Option<bool>,
    /// It can be selected in the list, tree or tab list it is in, and whether
    /// it is. Selecting it is a `Click`. Not for a menu's items: Windows then
    /// takes no click on them.
    pub selected: Option<bool>,
    /// What it opens.
    pub popup: Option<AccessPopup>,
    /// The key that does what a click does from anywhere in the window, as the
    /// user is shown it ("Ctrl+S").
    pub shortcut: Option<String>,
    /// Its place among its siblings, when not all of them are reported (a long
    /// list of which only the rows in view exist).
    pub position: Option<AccessPosition>,
    /// Its depth, from 1, in a tree whose items are all reported side by side
    /// rather than one below the other.
    pub level: Option<usize>,
    /// It can't be used now. A widget whose `is_enabled` is false, or that
    /// sits in a blocked scope, need not say so.
    pub disabled: bool,
    /// It can be read and used, but its text or value can't be changed.
    pub read_only: bool,
    /// Nothing outside it can be used while it is the active modal: only it is
    /// reported then.
    pub modal: bool,
    /// It runs vertically (a slider).
    pub vertical: bool,
    /// Its name is spoken, when the user pauses, as it appears and whenever
    /// the name changes, wherever the focus is: a status line, a count of
    /// results. Not the description or the value, nor what is inside it. To
    /// stop, drop the name along with this; Linux speaks no name that was
    /// there before. One that was hidden for a while, say behind a modal
    /// dialog, is spoken again when it returns.
    pub live: bool,
    /// What it can be asked to do. `Focus` is added for every focusable
    /// widget, so a widget lists the others only.
    pub actions: Vec<AccessActionKind>,
    /// Where it is in the widget's local space (Y-up), when that is not the
    /// whole widget: a dialog's panel, not all of what it dims.
    pub bounds: Option<Rect>,
    /// The child widgets are part of this node (a button's label) and are not
    /// reported. If the widget takes no focus itself, asking for the focus here
    /// gives it to the first one among them that does.
    pub children_folded: bool,
    /// With no name of its own, it is called by the labels below it.
    pub name_from_descendants: bool,
    /// The parts the widget draws itself, in reading order. They come before
    /// its child widgets.
    pub virtual_children: Vec<AccessVirtualChild>,
    /// The key of the virtual child reported as focused while the widget has
    /// the focus (a radio group's selected option). While the widget is the
    /// active modal ([`Widget::has_active_modal`]) that part is the focus
    /// though the app's focus is elsewhere: the highlighted row of an open
    /// menu, or the menu itself while no row is highlighted.
    pub active_child: Option<u64>,
}

impl AccessNode {
    pub fn new(role: AccessRole) -> Self {
        Self {
            role,
            name: None,
            description: None,
            value: None,
            text: None,
            placeholder: None,
            range: None,
            toggled: None,
            expanded: None,
            selected: None,
            popup: None,
            shortcut: None,
            position: None,
            level: None,
            disabled: false,
            read_only: false,
            modal: false,
            vertical: false,
            live: false,
            actions: Vec::new(),
            bounds: None,
            children_folded: false,
            name_from_descendants: false,
            virtual_children: Vec::new(),
            active_child: None,
        }
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// See [`text`](Self::text).
    pub fn with_text(mut self, text: AccessText) -> Self {
        self.text = Some(text);
        self
    }

    /// See [`placeholder`](Self::placeholder).
    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn with_range(mut self, range: AccessRange) -> Self {
        self.range = Some(range);
        self
    }

    pub fn with_toggled(mut self, toggled: AccessToggled) -> Self {
        self.toggled = Some(toggled);
        self
    }

    /// See [`expanded`](Self::expanded).
    pub fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// See [`selected`](Self::selected).
    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// See [`popup`](Self::popup).
    pub fn with_popup(mut self, popup: AccessPopup) -> Self {
        self.popup = Some(popup);
        self
    }

    /// See [`shortcut`](Self::shortcut).
    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// See [`position`](Self::position).
    pub fn with_position(mut self, position: AccessPosition) -> Self {
        self.position = Some(position);
        self
    }

    /// See [`level`](Self::level).
    pub fn with_level(mut self, level: usize) -> Self {
        self.level = Some(level);
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// See [`read_only`](Self::read_only).
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn with_modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    pub fn with_vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }

    /// See [`live`](Self::live).
    pub fn with_live(mut self, live: bool) -> Self {
        self.live = live;
        self
    }

    /// Add one action to those it supports.
    pub fn with_action(mut self, action: AccessActionKind) -> Self {
        if !self.actions.contains(&action) {
            self.actions.push(action);
        }
        self
    }

    /// See [`bounds`](Self::bounds).
    pub fn with_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// See [`children_folded`](Self::children_folded).
    pub fn with_children_folded(mut self) -> Self {
        self.children_folded = true;
        self
    }

    /// See [`name_from_descendants`](Self::name_from_descendants).
    pub fn with_name_from_descendants(mut self) -> Self {
        self.name_from_descendants = true;
        self
    }

    /// Add one part the widget draws itself.
    pub fn with_virtual_child(mut self, child: AccessVirtualChild) -> Self {
        self.virtual_children.push(child);
        self
    }

    /// See [`active_child`](Self::active_child).
    pub fn with_active_child(mut self, key: Option<u64>) -> Self {
        self.active_child = key;
        self
    }
}

/// A part a widget draws itself, with no widget of its own (one option of a
/// radio group).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessVirtualChild {
    /// Tells it from every other part of the same widget, the parts of parts
    /// included, and stays with it from one description to the next. An action
    /// on the part comes to the widget with this key.
    pub key: u64,
    /// Where it is in the widget's local space (Y-up).
    pub bounds: Rect,
    /// What it is. It is disabled with its widget. Listing
    /// [`AccessActionKind::Focus`] means the widget can move its own focus, or
    /// an open popup's highlight, to this part when asked.
    pub node: AccessNode,
}

impl AccessVirtualChild {
    pub fn new(key: u64, bounds: Rect, node: AccessNode) -> Self {
        Self { key, bounds, node }
    }
}

/// Naming a widget for assistive technology from app code.
pub trait AccessExt: Widget + Sized {
    /// Call this widget `name` in the accessibility tree, whatever it calls
    /// itself: for a button showing only an icon, or a panel that should be
    /// announced. A widget that does not describe itself becomes a group of
    /// that name.
    ///
    /// Writes [`WidgetBase::access_name`](crate::WidgetBase::access_name); a
    /// widget without a `WidgetBase` has nowhere to keep it, and the call has
    /// no effect.
    fn with_access_name(mut self, name: impl Into<Arc<str>>) -> Self {
        if let Some(base) = self.widget_base_mut() {
            base.access_name = Some(name.into());
        }
        self
    }
}

impl<W: Widget> AccessExt for W {}
