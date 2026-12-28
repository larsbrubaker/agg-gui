//! Whether focus is shown (`WidgetBase::focus_visible`) after a Tab the
//! focused widget takes: a widget with several stops of its own moves on inside
//! itself, which is a keyboard move like any other, while a Tab typed into a
//! text is not. `TabView`'s ring is tested in `widgets/tab_view/keys_tests.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers, MouseButton};
use crate::layout_props::WidgetBase;
use crate::text::Font;
use crate::widgets::{Button, FlexColumn};
use crate::{App, Rect, Size, Widget};

const VIEW: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// Takes the focus and every Tab.
#[derive(Default)]
struct TakesTab {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    text: bool,
    modal: Rc<Cell<bool>>,
}

impl Widget for TakesTab {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accepts_text_input(&self) -> bool {
        self.text
    }
    fn has_active_modal(&self) -> bool {
        self.modal.get()
    }
    fn layout(&mut self, available: Size) -> Size {
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::KeyDown { key: Key::Tab, .. } => EventResult::Consumed,
            _ => EventResult::Ignored,
        }
    }
}

/// `first` above `second`, with the focus given to `first` by a press.
fn pressed(first: TakesTab, second: TakesTab) -> App {
    let column = FlexColumn::new()
        .add_flex(Box::new(first), 1.0)
        .add_flex(Box::new(second), 1.0);
    let mut app = App::new(Box::new(column));
    app.layout(VIEW);
    app.on_mouse_down(100.0, 20.0, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(100.0, 20.0, MouseButton::Left, Modifiers::default());
    assert_eq!(app.focused_path(), Some([0].as_slice()));
    assert!(!shown(&app));
    app
}

fn shown(app: &App) -> bool {
    let first = app.root().children()[0].widget_base();
    first.expect("a base").focus_visible
}

#[test]
fn a_tab_the_focused_widget_takes_shows_the_focus() {
    for shift in [false, true] {
        let mut app = pressed(TakesTab::default(), TakesTab::default());
        let mods = |alt| Modifiers {
            shift,
            alt,
            ..Modifiers::default()
        };
        app.on_key_down(Key::Tab, mods(true));
        assert!(!shown(&app), "Alt+Tab is no move");
        app.on_key_down(Key::Tab, mods(false));
        assert!(shown(&app));
        app.on_mouse_down(100.0, 20.0, MouseButton::Left, Modifiers::default());
        assert!(!shown(&app), "a press hides it again");
    }
}

#[test]
fn a_tab_typed_into_a_text_is_no_move() {
    let text = TakesTab {
        text: true,
        ..TakesTab::default()
    };
    let mut app = pressed(text, TakesTab::default());
    app.on_key_down(Key::Tab, Modifiers::default());
    assert!(!shown(&app));
    // Nor does what takes the text's place show a ring for it.
    let font = Arc::new(Font::from_slice(super::TEST_FONT).expect("font"));
    app.root_mut().children_mut()[0] = Box::new(Button::new("Go", font));
    app.layout(VIEW);
    assert_eq!(app.focused_path(), Some([0].as_slice()));
    assert!(!shown(&app));
}

#[test]
fn a_tab_a_popup_elsewhere_takes_does_not_show_the_focus() {
    let popup = TakesTab::default();
    let open = Rc::clone(&popup.modal);
    let mut app = pressed(TakesTab::default(), popup);
    open.set(true);
    app.on_key_down(Key::Tab, Modifiers::default());
    assert_eq!(app.focused_path(), Some([0].as_slice()));
    assert!(!shown(&app));
}
