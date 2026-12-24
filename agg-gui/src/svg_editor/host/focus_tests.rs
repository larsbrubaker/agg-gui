//! A focused `SvgEditor` keeps the keyboard when the app builds the tree
//! around it again, whatever widget the allocator puts at its old address.
//!
//! `App` knows the focused widget by the stamp in its `WidgetBase`
//! (`widget/app/focus_change.rs`). An editor known only by its address lost
//! the keyboard to a widget built with its replacement and given that
//! address: with two editors in a panel, to the other editor.

use super::*;
use crate::{App, WidgetBase};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const SIZE: Size = Size {
    width: 200.0,
    height: 40.0,
};
const FOCUS_ID: u64 = 0x5E1F;

type Log = Rc<RefCell<Vec<String>>>;

/// A host logging the focus and the deletes its editor passes on, with or
/// without a `WidgetBase` of its own. On its own it is the panel around the
/// editors, which are its children side by side.
#[derive(Default)]
struct Host {
    shows: Rc<Cell<&'static str>>,
    log: Log,
    base: Option<WidgetBase>,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Host {
    fn note(&self, what: &str) {
        self.log
            .borrow_mut()
            .push(format!("{} {what}", self.shows.get()));
    }
}

impl Widget for Host {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        self.base.as_ref()
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        self.base.as_mut()
    }
    fn focus_id(&self) -> Option<u64> {
        Some(FOCUS_ID)
    }
    fn layout(&mut self, available: Size) -> Size {
        let w = available.width / self.children.len().max(1) as f64;
        for (i, child) in self.children.iter_mut().enumerate() {
            child.layout(Size::new(w, available.height));
            child.set_bounds(Rect::new(i as f64 * w, 0.0, w, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::FocusGained => self.note("gained"),
            Event::FocusLost => self.note("lost"),
            _ => {}
        }
        EventResult::Ignored
    }
}

impl EditorHost for Host {
    fn draft_input(&mut self, _event: &Event) -> Response {
        Response::Pass
    }
    fn append(&mut self, _contour: Contour) {}
    fn press(&mut self, _pos: Point, _button: MouseButton, _modifiers: &Modifiers) {}
    fn motion(&mut self, _pos: Point) -> bool {
        false
    }
    fn release(&mut self, _pos: Point) {}
    fn command(&mut self, command: EditorCommand) -> bool {
        if command == EditorCommand::Delete {
            self.note("delete");
        }
        true
    }
}

/// An editor of `shows`, and the cell naming what it shows.
fn editor(
    shows: &'static str,
    log: &Log,
    base: Option<WidgetBase>,
) -> (SvgEditor<Host>, Rc<Cell<&'static str>>) {
    let shows = Rc::new(Cell::new(shows));
    let host = Host {
        shows: Rc::clone(&shows),
        log: Rc::clone(log),
        base,
        ..Host::default()
    };
    (SvgEditor::with_host(host), shows)
}

/// A container of `children`, side by side.
fn panel(children: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    Box::new(Host {
        children,
        ..Host::default()
    })
}

/// The keyboard is in the second of a panel's two editors when the panel is
/// built again and its new first editor gets the old second one's address:
/// here it is the old one's allocation, showing something else and with a new
/// `WidgetBase`, as a widget just built has. The new second editor is told it
/// has the keyboard and gets the next Backspace.
#[test]
fn a_rebuilt_editor_keeps_the_keyboard_when_another_gets_its_old_address() {
    for with_base in [false, true] {
        let base = || with_base.then(WidgetBase::new);
        let log = Log::default();
        let (first, _) = editor("old first", &log, base());
        let (second, second_shows) = editor("old second", &log, base());
        let editors = panel(vec![Box::new(first), Box::new(second)]);
        let mut app = App::new(panel(vec![editors]));
        app.layout(SIZE);
        app.on_mouse_down(150.0, 20.0, MouseButton::Left, Modifiers::default());
        app.on_mouse_up(150.0, 20.0, MouseButton::Left, Modifiers::default());
        assert_eq!(*log.borrow(), ["old second gained"]);
        log.borrow_mut().clear();

        let old_panel = &mut app.root_mut().children_mut()[0];
        let mut at_old_address = old_panel.children_mut().pop().unwrap();
        second_shows.set("new first");
        if let Some(base) = at_old_address.widget_base_mut() {
            *base = WidgetBase::new();
        }
        let (second, _) = editor("new second", &log, base());
        *old_panel = panel(vec![at_old_address, Box::new(second)]);
        app.layout(SIZE);
        app.on_key_down(Key::Backspace, Modifiers::default());

        assert_eq!(
            *log.borrow(),
            ["new second gained", "new second delete"],
            "host with a base: {with_base}"
        );
        assert_eq!(app.focused_path(), Some(&[0usize, 1][..]));
    }
}

/// An editor whose host has a `WidgetBase` answers with that one, so there is
/// no second name or tooltip.
#[test]
fn an_editor_has_the_base_of_its_host_when_there_is_one() {
    let base = WidgetBase::new().with_name("Outline");
    let (mut editor, _) = editor("outline", &Log::default(), Some(base));
    editor.set_tooltip_text(Some("Click a point".into()));

    let host = editor.host.widget_base().unwrap();
    assert!(std::ptr::eq(host, editor.widget_base().unwrap()));
    assert_eq!(editor.id(), Some("Outline"));
    assert_eq!(editor.tooltip_text(), Some("Click a point"));
    assert_eq!(editor.host.tooltip_text(), Some("Click a point"));
    assert_eq!(editor.focus_id(), Some(FOCUS_ID));
}
