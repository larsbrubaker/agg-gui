//! What a widget says of itself to assistive technology: [`AccessNode`] and
//! the small types in it, the actions it can be asked for, and [`AccessExt`],
//! with which an app names a widget.
//!
//! These are plain values. Which widgets are asked, and what becomes of the
//! answers (names cleaned, disabled scopes applied), is `access/walk.rs`.

use crate::geometry::Rect;
use crate::Widget;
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

/// Something an assistive technology asks a node to do.
#[derive(Clone, Debug, PartialEq)]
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
}

/// What a widget says of itself. Build one with [`new`](Self::new) and the
/// `with_*` methods.
///
/// The same type carries the resolved answer in an
/// [`AccessSnapshotNode`](super::AccessSnapshotNode): there the name is final,
/// `disabled` and `actions` account for the scopes around the widget, and the
/// fields that only steer the walk (`bounds`, `children_folded`,
/// `name_from_descendants`, `virtual_children`, `active_child`) are at their
/// defaults.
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
    /// Its value as a number.
    pub range: Option<AccessRange>,
    pub toggled: Option<AccessToggled>,
    /// It can't be used now. A widget whose `is_enabled` is false, or that
    /// sits in a blocked scope, need not say so.
    pub disabled: bool,
    /// Nothing outside it can be used while it is the active modal: only it is
    /// reported then.
    pub modal: bool,
    /// It runs vertically (a slider).
    pub vertical: bool,
    /// What it can be asked to do. `Focus` is added for every focusable
    /// widget, so a widget lists the others only.
    pub actions: Vec<AccessActionKind>,
    /// Where it is in the widget's local space (Y-up), when that is not the
    /// whole widget: a dialog's panel, not all of what it dims.
    pub bounds: Option<Rect>,
    /// The child widgets are part of this node (a button's label) and are not
    /// reported.
    pub children_folded: bool,
    /// With no name of its own, it is called by the labels below it.
    pub name_from_descendants: bool,
    /// The parts the widget draws itself, in reading order. They come before
    /// its child widgets.
    pub virtual_children: Vec<AccessVirtualChild>,
    /// The key of the virtual child reported as focused while the widget has
    /// the focus (a radio group's selected option).
    pub active_child: Option<u64>,
}

impl AccessNode {
    pub fn new(role: AccessRole) -> Self {
        Self {
            role,
            name: None,
            description: None,
            value: None,
            range: None,
            toggled: None,
            disabled: false,
            modal: false,
            vertical: false,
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

    pub fn with_range(mut self, range: AccessRange) -> Self {
        self.range = Some(range);
        self
    }

    pub fn with_toggled(mut self, toggled: AccessToggled) -> Self {
        self.toggled = Some(toggled);
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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
    /// [`AccessActionKind::Focus`] means the widget can move its own focus to
    /// this part when asked.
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
