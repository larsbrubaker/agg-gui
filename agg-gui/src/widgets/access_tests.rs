//! What the basic controls tell a screen reader and do for one, tested as a
//! shell uses them: real widgets in an [`App`], laid out, read and operated
//! through an [`AccessTree`]. This file holds the harness, the simple controls
//! and the audit that every control has a name; the files in `access_tests/`
//! hold the rest.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::access::*;
use crate::text::Font;
use crate::{App, Rect, Size, Widget};

mod combo;
mod document_tabs;
mod list;
mod menu;
mod menu_bar;
mod number;
mod password;
mod radio;
mod segmented;
mod slider;
mod suggestions;
mod tab_view;
mod text_area;
mod text_field;
mod tree;
mod window;

const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");
const VIEW: Size = Size {
    width: 400.0,
    height: 600.0,
};

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// An app and the shell's tree of it.
struct Screen {
    app: App,
    tree: AccessTree,
}

impl Screen {
    /// `widgets` one above the other.
    fn column(widgets: Vec<Box<dyn Widget>>) -> Self {
        let mut column = FlexColumn::new();
        for w in widgets {
            column = column.add(w);
        }
        Self::of(Box::new(column))
    }

    fn one(widget: impl Widget + 'static) -> Self {
        Self::column(vec![Box::new(widget)])
    }

    fn of(root: Box<dyn Widget>) -> Self {
        let mut screen = Self {
            app: App::new(root),
            tree: AccessTree::new(),
        };
        screen.frame();
        screen
    }

    /// Lay out and tell the tree, as a shell does each frame.
    fn frame(&mut self) {
        self.app.layout(VIEW);
        self.tree.update(&self.app, "Test");
    }

    fn all(&self) -> Vec<AccessSnapshotNode> {
        self.tree.full().expect("updated").nodes
    }

    /// The only node with this role.
    fn role(&self, role: AccessRole) -> AccessSnapshotNode {
        let mut found: Vec<_> = self
            .all()
            .into_iter()
            .filter(|n| n.node.role == role)
            .collect();
        assert_eq!(found.len(), 1, "one {role:?}: {found:?}");
        found.remove(0)
    }

    fn find(&self, name: &str) -> Option<AccessSnapshotNode> {
        self.all()
            .into_iter()
            .find(|n| n.node.name.as_deref() == Some(name))
    }

    fn named(&self, name: &str) -> AccessSnapshotNode {
        self.find(name)
            .unwrap_or_else(|| panic!("no node named {name}: {:?}", self.outline()))
    }

    /// Each node but the window as "role name", in reading order.
    fn outline(&self) -> Vec<String> {
        self.all()[1..]
            .iter()
            .map(|n| {
                let name = n.node.name.as_deref().unwrap_or("-");
                format!("{:?} {name}", n.node.role)
            })
            .collect()
    }

    /// Draw a frame, then tell the tree: an open popup learns only from
    /// painting where its host is.
    fn painted_frame(&mut self) {
        let mut pixels = crate::Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
        self.app.layout(VIEW);
        self.app.paint(&mut crate::GfxCtx::new(&mut pixels));
        self.tree.update(&self.app, "Test");
    }

    /// The text a client reads of the node `id`.
    fn text(&self, id: AccessNodeId) -> String {
        self.tree.text(id).expect("a text")
    }

    /// The selection of the node `id`: how many characters are before its
    /// anchor and before its caret.
    fn selection(&self, id: AccessNodeId) -> (usize, usize) {
        let node = self.tree.node(id).expect("reported");
        let text = node.text.as_ref().expect("a text");
        let place = |at: AccessTextPosition| {
            let before = text.runs.iter().take_while(|run| **run != at.run);
            let count = |run| {
                let run = self.tree.text_run(id, run).expect("told");
                run.text.character_lengths.len()
            };
            before.map(|run| count(*run)).sum::<usize>() + at.character
        };
        let (anchor, caret) = text.selection.expect("a selection");
        (place(anchor), place(caret))
    }

    fn key(&mut self, key: crate::Key, mods: crate::Modifiers) {
        self.app.on_key_down(key, mods);
        self.frame();
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.key(crate::Key::Char(c), crate::Modifiers::default());
        }
    }

    /// Take the focus away, by a click where nothing is.
    fn blur(&mut self) {
        let (left, mods) = (crate::MouseButton::Left, crate::Modifiers::default());
        self.app.on_mouse_down(390.0, 590.0, left, mods);
        self.app.on_mouse_up(390.0, 590.0, left, mods);
        self.frame();
        assert!(!self.app.has_focus());
    }

    /// The name of the node a client is told has the focus.
    fn focused(&self) -> String {
        let focus = self.tree.full().expect("updated").focus;
        let node = self.tree.node(focus).expect("reported");
        node.node.name.clone().unwrap_or_else(|| "-".to_owned())
    }

    /// Ask for `action` on `id`, then draw a frame.
    fn act(&mut self, id: AccessNodeId, action: AccessAction) -> bool {
        let done = self.tree.perform(&mut self.app, id, &action);
        self.frame();
        done
    }

    fn click(&mut self, name: &str) -> bool {
        let id = self.named(name).id;
        self.act(id, AccessAction::Click)
    }
}

/// A callback counter, and a closure that adds to it.
fn counter() -> (Rc<Cell<u32>>, impl FnMut()) {
    let count = Rc::new(Cell::new(0));
    let add = Rc::clone(&count);
    (count, move || add.set(add.get() + 1))
}

/// A log of the values a callback was told, and the callback.
fn log<T: 'static>() -> (Rc<RefCell<Vec<T>>>, impl FnMut(T)) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let add = Rc::clone(&log);
    (log, move |v| add.borrow_mut().push(v))
}

const CLICK_FOCUS: [AccessActionKind; 2] = [AccessActionKind::Click, AccessActionKind::Focus];

#[test]
fn a_label_is_its_text_and_an_icon_or_nothing_is_no_label() {
    let screen = Screen::column(vec![
        Box::new(Label::new("Hello", font())),
        Box::new(Label::new("", font())),
        Box::new(Label::new("\u{F00D}", font())),
    ]);
    assert_eq!(screen.outline(), ["Label Hello"]);
    assert!(screen.named("Hello").node.actions.is_empty());
}

#[test]
fn a_button_is_one_node_and_clicks_once() {
    let (count, add) = counter();
    let mut screen = Screen::one(Button::new("Save", font()).on_click(add));
    assert_eq!(screen.outline(), ["Button Save"], "its label is part of it");
    let node = screen.named("Save").node;
    assert_eq!(node.actions, CLICK_FOCUS);
    assert_eq!(node.toggled, None, "a plain button is no toggle");
    assert!(screen.click("Save"));
    assert_eq!(count.get(), 1);
}

#[test]
fn a_button_told_when_it_is_active_is_a_toggle() {
    let on = Rc::new(Cell::new(false));
    let (read, write) = (Rc::clone(&on), Rc::clone(&on));
    let mut screen = Screen::one(
        Button::new("Bold", font())
            .with_active_fn(move || read.get())
            .on_click(move || write.set(!write.get())),
    );
    assert_eq!(screen.named("Bold").node.toggled, Some(AccessToggled::Off));
    assert!(screen.click("Bold"));
    assert_eq!(screen.named("Bold").node.toggled, Some(AccessToggled::On));
}

#[test]
fn an_icon_button_is_called_by_its_tooltip() {
    let screen = Screen::one(Widget::with_tooltip(
        Button::new("\u{F00D}", font()),
        "Delete the row",
    ));
    assert_eq!(screen.outline(), ["Button Delete the row"]);
}

#[test]
fn a_clickable_card_is_one_button_called_by_its_labels() {
    let (count, add) = counter();
    let card = FlexColumn::new()
        .add(Box::new(Label::new("Beginner", font())))
        .add(Box::new(Label::new("3 lessons", font())));
    let mut screen = Screen::one(Clickable::new(Box::new(card)).on_click(add));
    assert_eq!(screen.outline(), ["Button Beginner 3 lessons"]);
    assert_eq!(screen.role(AccessRole::Button).node.actions, CLICK_FOCUS);
    assert!(screen.click("Beginner 3 lessons"));
    assert_eq!(count.get(), 1);
}

/// A card that takes the focus itself does so whatever is inside it.
#[test]
fn a_card_keeps_the_focus_from_the_button_in_it() {
    let card = Clickable::new(Box::new(Button::new("Inside", font()))).with_access_name("Card");
    let mut screen = Screen::one(card);
    assert_eq!(screen.outline(), ["Button Card"]);
    let id = screen.named("Card").id;
    for _ in 0..2 {
        assert!(screen.act(id, AccessAction::Focus));
        assert_eq!(screen.focused(), "Card");
        assert_eq!(screen.app.focused_widget_type_name(), Some("Clickable"));
        // On to the button inside, and back.
        screen.app.on_key_down(crate::Key::Tab, Default::default());
        assert_eq!(screen.app.focused_widget_type_name(), Some("Button"));
        screen.frame();
        assert_eq!(screen.focused(), "Card", "the button is part of it");
    }
}

#[test]
fn a_checkbox_tells_its_live_state_and_toggles() {
    let cell = Rc::new(Cell::new(false));
    let mixed = Rc::new(Cell::new(false));
    let is_mixed = Rc::clone(&mixed);
    let (told, tell) = log();
    let mut screen = Screen::one(
        Checkbox::new("Grid", font(), true)
            .with_state_cell(Rc::clone(&cell))
            .with_indeterminate_fn(move || is_mixed.get())
            .on_change(tell),
    );
    let toggled = |s: &Screen| s.role(AccessRole::CheckBox).node.toggled;
    assert_eq!(screen.outline(), ["CheckBox Grid"]);
    assert_eq!(screen.named("Grid").node.actions, CLICK_FOCUS);
    assert_eq!(toggled(&screen), Some(AccessToggled::Off), "the cell's");
    assert!(screen.click("Grid"));
    assert_eq!(*told.borrow(), [true]);
    assert!(cell.get());
    assert_eq!(toggled(&screen), Some(AccessToggled::On));
    mixed.set(true);
    screen.frame();
    assert_eq!(toggled(&screen), Some(AccessToggled::Mixed));
}

#[test]
fn a_switch_is_named_by_the_app_and_toggles() {
    let (told, tell) = log();
    let mut screen = Screen::one(
        ToggleSwitch::new(false)
            .on_change(tell)
            .with_access_name("Dark mode"),
    );
    let node = screen.role(AccessRole::Switch).node;
    assert_eq!(node.name.as_deref(), Some("Dark mode"));
    assert_eq!(node.toggled, Some(AccessToggled::Off));
    assert_eq!(node.actions, CLICK_FOCUS);
    assert!(screen.click("Dark mode"));
    assert_eq!(*told.borrow(), [true]);
    let node = screen.role(AccessRole::Switch).node;
    assert_eq!(node.toggled, Some(AccessToggled::On));
}

#[test]
fn a_link_is_followed_by_a_click() {
    let (count, add) = counter();
    let mut screen = Screen::one(Hyperlink::new("agg-gui on GitHub", font()).on_click(add));
    assert_eq!(screen.outline(), ["Link agg-gui on GitHub"]);
    assert_eq!(screen.role(AccessRole::Link).node.actions, CLICK_FOCUS);
    assert!(screen.click("agg-gui on GitHub"));
    assert_eq!(count.get(), 1);
}

#[test]
fn a_progress_bar_reads_as_the_percentage_it_shows() {
    let screen = Screen::one(ProgressBar::new(0.426, font()).with_access_name("Download"));
    let bar = screen.role(AccessRole::ProgressBar);
    assert_eq!(bar.node.name.as_deref(), Some("Download"));
    assert_eq!(bar.node.value.as_deref(), Some("43%"));
    let range = bar.node.range.expect("a range");
    assert_eq!((range.value, range.min, range.max), (0.426, 0.0, 1.0));
    assert!(bar.node.actions.is_empty());
    assert!(!bar.focusable);
}

#[test]
fn a_disabled_control_offers_and_does_nothing() {
    let (count, add) = counter();
    let add = Rc::new(RefCell::new(add));
    let hit = |add: &Rc<RefCell<_>>| {
        let add: Rc<RefCell<dyn FnMut()>> = Rc::clone(add) as _;
        move || (add.borrow_mut())()
    };
    let (a, b, c, d, e, f) = (
        hit(&add),
        hit(&add),
        hit(&add),
        hit(&add),
        hit(&add),
        hit(&add),
    );
    let mut screen = Screen::column(vec![
        Box::new(
            Button::new("Button", font())
                .with_enabled_fn(|| false)
                .on_click(a),
        ),
        Box::new(
            Clickable::new(Box::new(Label::new("Card", font())))
                .with_enabled_fn(|| false)
                .on_click(b),
        ),
        Box::new(
            Checkbox::new("Check", font(), false)
                .with_enabled(false)
                .on_change(move |_| c()),
        ),
        Box::new(
            ToggleSwitch::new(false)
                .with_enabled_fn(|| false)
                .on_change(move |_| d())
                .with_access_name("Switch"),
        ),
        Box::new(
            RadioButton::new("Radio", font())
                .with_enabled(false)
                .on_click(e),
        ),
        Box::new(
            Slider::new(1.0, 0.0, 10.0, font())
                .with_enabled_fn(|| false)
                .on_change(move |_| f())
                .with_access_name("Slider"),
        ),
    ]);
    for name in ["Button", "Card", "Check", "Switch", "Radio", "Slider"] {
        let node = screen.named(name);
        assert!(node.node.disabled, "{name}");
        assert!(node.node.actions.is_empty() && !node.focusable, "{name}");
        for action in [
            AccessAction::Click,
            AccessAction::Focus,
            AccessAction::Increment,
            AccessAction::SetValue(5.0),
        ] {
            assert!(!screen.act(node.id, action), "{name}");
        }
    }
    assert_eq!(count.get(), 0);
}

/// The focusable nodes nobody could tell apart by ear.
fn nameless(nodes: &[AccessSnapshotNode]) -> Vec<&AccessSnapshotNode> {
    nodes
        .iter()
        .filter(|n| n.focusable && n.node.name.is_none())
        .collect()
}

#[test]
fn every_focusable_control_has_a_name() {
    let mut screen = Screen::column(vec![
        Box::new(Button::new("Button", font())),
        Box::new(Widget::with_tooltip(
            Button::new("\u{F00D}", font()),
            "Icon",
        )),
        Box::new(Clickable::new(Box::new(Label::new("Card", font())))),
        Box::new(Checkbox::new("Check", font(), false)),
        Box::new(ToggleSwitch::new(false).with_access_name("Switch")),
        Box::new(RadioButton::new("Radio", font())),
        Box::new(RadioGroup::new(vec!["A", "B"], 0, font()).with_access_name("Group")),
        Box::new(Slider::new(0.5, 0.0, 1.0, font()).with_access_name("Slider")),
        Box::new(Hyperlink::new("Link", font())),
        Box::new(TextField::new(font()).with_access_name("Field")),
        Box::new(DragValue::new(1.0, 0.0, 9.0, font()).with_access_name("Drag")),
    ]);
    let nodes = screen.all();
    // Eleven controls, and the group's selected option.
    assert_eq!(nodes.iter().filter(|n| n.focusable).count(), 12);
    assert!(nameless(&nodes).is_empty(), "{:?}", nameless(&nodes));
    assert!(nodes.iter().all(|n| n.node.role != AccessRole::Unknown));
    // Each can be given the focus, and then has it.
    for node in nodes.iter().filter(|n| n.focusable) {
        assert!(screen.act(node.id, AccessAction::Focus), "{node:?}");
        assert!(screen.app.has_focus());
    }
}

#[test]
fn the_audit_finds_a_nameless_control() {
    let screen = Screen::one(ToggleSwitch::new(false));
    assert_eq!(nameless(&screen.all()).len(), 1);
}
