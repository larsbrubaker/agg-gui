//! Accessibility: what is in the window, for a screen reader.
//!
//! agg-gui draws every pixel itself, so the operating system sees one blank
//! window unless the app says what is in it. This module says it, in
//! agg-gui's own types: which controls there are, what each is called, its
//! state, where it is, and what can be done with it. A shell maps that to the
//! platform and brings the user's requests back.
//!
//! # Naming a control
//!
//! The simple built-in controls describe themselves, and one that shows text
//! is called by it. Name the ones that show none: a switch, a slider, a button
//! with only an icon. The name wins over the widget's own; without one, a
//! `with_tooltip` text serves.
//!
//! ```
//! use agg_gui::{AccessExt, ToggleSwitch};
//!
//! let wifi = ToggleSwitch::new(true).with_access_name("Wi-Fi");
//! ```
//!
//! # A widget of your own
//!
//! [`Widget::access_node`](crate::Widget::access_node) says what the widget is
//! now, and
//! [`Widget::perform_access_action`](crate::Widget::perform_access_action) does
//! what the user asks for, running the same code as the mouse and the keyboard
//! do. Only actions the node lists arrive. Leave the rest to agg-gui: focus,
//! position, and being disabled along with a surrounding panel.
//!
//! ```
//! use agg_gui::{AccessAction, AccessActionKind, AccessNode, AccessRange, AccessRole, Widget};
//! # use agg_gui::{DrawCtx, Event, EventResult, Rect, Size, WidgetBase};
//!
//! /// One to five stars.
//! struct Rating {
//!     stars: f64,
//!     // bounds, children, WidgetBase ...
//! #   bounds: Rect, children: Vec<Box<dyn Widget>>, base: WidgetBase,
//! }
//!
//! impl Rating {
//!     fn set_stars(&mut self, stars: f64) {
//!         self.stars = stars.round().clamp(1.0, 5.0);
//!     }
//! }
//!
//! impl Widget for Rating {
//!     fn access_node(&self) -> Option<AccessNode> {
//!         Some(
//!             AccessNode::new(AccessRole::Slider)
//!                 .with_value(format!("{} stars", self.stars))
//!                 .with_range(AccessRange::new(self.stars, 1.0, 5.0).with_step(1.0))
//!                 .with_action(AccessActionKind::Increment)
//!                 .with_action(AccessActionKind::Decrement)
//!                 .with_action(AccessActionKind::SetValue),
//!         )
//!     }
//!
//!     fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
//!         match action {
//!             AccessAction::Increment => self.set_stars(self.stars + 1.0),
//!             AccessAction::Decrement => self.set_stars(self.stars - 1.0),
//!             AccessAction::SetValue(stars) => self.set_stars(*stars),
//!             _ => return false,
//!         }
//!         true
//!     }
//!     // bounds, layout, paint, on_event ...
//! # fn bounds(&self) -> Rect { self.bounds }
//! # fn set_bounds(&mut self, b: Rect) { self.bounds = b; }
//! # fn children(&self) -> &[Box<dyn Widget>] { &self.children }
//! # fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> { &mut self.children }
//! # fn layout(&mut self, available: Size) -> Size { available }
//! # fn paint(&mut self, _: &mut dyn DrawCtx) {}
//! # fn on_event(&mut self, _: &Event) -> EventResult { EventResult::Ignored }
//! # fn widget_base(&self) -> Option<&WidgetBase> { Some(&self.base) }
//! # fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> { Some(&mut self.base) }
//! }
//! ```
//!
//! A widget made of others needs none of this unless it is one thing to the
//! user: [`with_children_folded`](AccessNode::with_children_folded) and
//! [`with_name_from_descendants`](AccessNode::with_name_from_descendants) make
//! a clickable card one button called by its labels.
//!
//! # Lists of controls
//!
//! A user can press the third "Delete" just as the app rebuilds its list, and
//! must not delete the row that moved up. agg-gui refuses an action when it
//! can't tell. Help it, and the user, who otherwise hears "Delete, Delete,
//! Delete":
//! - name each row's button for its row:
//!   `with_access_name("Delete report.txt")`. Where the app reuses a row's
//!   widgets for other data, only the name tells the rows apart;
//! - give a widget of your own a `WidgetBase`, or a
//!   [`Widget::id`](crate::Widget::id). Without either it is known only by its
//!   address, which a rebuilt list hands on to the next row.
//!
//! # Parts a widget draws itself
//!
//! What has no widget of its own is reported as a virtual child, under a key
//! that stays with it. An action on it arrives with that key.
//!
//! ```
//! use agg_gui::{AccessAction, AccessActionKind, AccessNode, AccessRole, AccessVirtualChild};
//! use agg_gui::{Rect, Widget};
//! # use agg_gui::{DrawCtx, Event, EventResult, Size, WidgetBase};
//!
//! /// A row of colours, drawn as 20-unit squares.
//! struct Swatches {
//!     names: Vec<&'static str>,
//!     chosen: usize,
//! #   bounds: Rect, children: Vec<Box<dyn Widget>>, base: WidgetBase,
//! }
//!
//! impl Widget for Swatches {
//!     fn access_node(&self) -> Option<AccessNode> {
//!         let mut node = AccessNode::new(AccessRole::Group).with_name("Colour");
//!         for (i, name) in self.names.iter().enumerate() {
//!             // Where it is in the widget, y up.
//!             let bounds = Rect::new(i as f64 * 20.0, 0.0, 20.0, 20.0);
//!             let swatch = AccessNode::new(AccessRole::Button)
//!                 .with_name(*name)
//!                 .with_action(AccessActionKind::Click);
//!             node = node.with_virtual_child(AccessVirtualChild::new(i as u64, bounds, swatch));
//!         }
//!         Some(node)
//!     }
//!
//!     fn perform_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
//!         match (action, part) {
//!             (AccessAction::Click, Some(i)) => self.chosen = i as usize,
//!             _ => return false,
//!         }
//!         true
//!     }
//! # fn bounds(&self) -> Rect { self.bounds }
//! # fn set_bounds(&mut self, b: Rect) { self.bounds = b; }
//! # fn children(&self) -> &[Box<dyn Widget>] { &self.children }
//! # fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> { &mut self.children }
//! # fn layout(&mut self, available: Size) -> Size { available }
//! # fn paint(&mut self, _: &mut dyn DrawCtx) {}
//! # fn on_event(&mut self, _: &Event) -> EventResult { EventResult::Ignored }
//! # fn widget_base(&self) -> Option<&WidgetBase> { Some(&self.base) }
//! # fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> { Some(&mut self.base) }
//! }
//! ```
//!
//! # Lists, trees and menus of your own
//!
//! `ListBox` holds `ListBoxOption`s, of which the user selects some; `List`
//! holds `ListItem`s, which are only read, with their own controls inside.
//! `MenuBar` needs nothing from you, and `TreeView`, `ReorderList` and
//! `ComboBox` nothing but a name. For yours:
//! - say [`selected`](AccessNode::selected) and
//!   [`expanded`](AccessNode::expanded) wherever they apply, and offer `Click`
//!   beside `Expand` and `Collapse`: macOS and Linux ask only for a click;
//! - the row the keys act on is the [`active_child`](AccessNode::active_child);
//! - with thousands of rows, report those around the view and give each its
//!   [`position`](AccessNode::position) among all of them;
//! - a widget that opens a [`PopupMenu`](crate::widgets::PopupMenu) hands its
//!   rows on with
//!   [`host_access_node`](crate::widgets::PopupMenu::host_access_node) and
//!   [`perform_access_action`](crate::widgets::PopupMenu::perform_access_action);
//! - a widget that wraps another and forwards its events by hand forwards
//!   both hooks too.
//!
//! # Testing it
//!
//! An [`AccessTree`] needs no window and no screen reader:
//!
//! ```
//! use agg_gui::{AccessAction, AccessExt, AccessToggled, AccessTree, App, Size, ToggleSwitch};
//!
//! let wifi = ToggleSwitch::new(true).with_access_name("Wi-Fi");
//! let mut app = App::new(Box::new(wifi));
//! app.layout(Size::new(200.0, 100.0));
//!
//! let mut tree = AccessTree::new();
//! let update = tree.update(&app, "Settings");
//! let is_wifi = |n: &&agg_gui::AccessSnapshotNode| n.node.name.as_deref() == Some("Wi-Fi");
//! let switch = update.nodes.iter().find(is_wifi).expect("reported");
//! assert_eq!(switch.node.toggled, Some(AccessToggled::On));
//!
//! assert!(tree.perform(&mut app, switch.id, &AccessAction::Click));
//! let update = tree.update(&app, "Settings");
//! assert_eq!(update.nodes[0].node.toggled, Some(AccessToggled::Off));
//! ```
//!
//! # Not covered yet
//!
//! - Editing text. A text field is reported as an unknown control with its
//!   given name; its text is not read and can't be set.
//! - Tables, tabs and segmented controls: labels and buttons that are widgets
//!   inside them are reported, but not rows, columns, or which one is selected.
//! - A widget hosted in a menu's row is reported itself, not what is inside it.
//! - What AccessKit does not pass on: macOS and Linux are not told whether
//!   something is expanded or how deep a tree row is, and macOS not a row's
//!   position either.
//! - The browser: only the native shell passes this on.
//!
//! # How it works
//!
//! The shell owns the [`AccessTree`], not the [`App`](crate::App): with no
//! assistive technology running nothing here is called, and it costs nothing.
//! With one, the shell calls [`AccessTree::update`] after each `App::paint`,
//! sends on what it returns, sends [`AccessTree::full`] to a client that
//! connects, and hands requests to [`AccessTree::perform`].
//!
//! The reported focus is the app's, with one exception. A popup takes the keys
//! while the app's focus stays where it was: a menu bar leaves it on the field
//! being edited. So while a widget is the active modal
//! ([`Widget::has_active_modal`](crate::Widget::has_active_modal)) and names an
//! [`active_child`](AccessNode::active_child), that part is the focus. Asked to
//! focus another part, such a widget moves its highlight, and the app's focus
//! stays.
//!
//! - `access/node.rs`: the vocabulary. The hooks are in
//!   `widget/widget_trait/access_hooks.rs`.
//! - `access/walk.rs`: one walk over the widgets, deciding which are reported,
//!   under which parent, named how and where.
//! - `access/stamp.rs` and `access/matching.rs`: which widget is which from one
//!   walk to the next, though the app rebuilds them.
//! - `access/tree.rs`: numbers the nodes, hands out what changed, and finds the
//!   live widget an action is for.
//! - `widget/app/access.rs`: delivers the action as an event is delivered.

mod matching;
mod node;
mod stamp;
mod tree;
mod walk;

pub use node::{
    AccessAction, AccessActionKind, AccessExt, AccessNode, AccessNodeId, AccessPopup,
    AccessPosition, AccessRange, AccessRole, AccessToggled, AccessVirtualChild,
};
pub use stamp::AccessStamp;
pub(crate) use stamp::Identity;
pub use tree::{AccessSnapshotNode, AccessTree, AccessUpdate};
pub(crate) use walk::describe;

#[cfg(test)]
mod tests;
