//! The editor owns input routing. A host supplies layout and painting,
//! a live document and its undo transaction boundaries. A scene-backed
//! host can leave undo/redo unhandled so they reach the scene history.
use super::*;
use crate::{EventResult, Modifiers, Rect, Size, Widget, WidgetBase};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditorCommand {
    SelectAll,
    Delete,
    Cancel,
    Undo,
    Redo,
    Copy,
    Paste,
    FitCurves,
}

pub trait EditorHost: Widget {
    fn fallback(&mut self, event: &Event) -> EventResult {
        self.on_event(event)
    }
    fn draft_input(&mut self, event: &Event) -> Response;
    fn append(&mut self, contour: Contour);
    fn press(&mut self, pos: Point, button: MouseButton, modifiers: &Modifiers);
    fn motion(&mut self, pos: Point) -> bool;
    fn release(&mut self, pos: Point);
    fn command(&mut self, command: EditorCommand) -> bool;
    fn intercept(&mut self, _: &Event) -> Option<EventResult> {
        None
    }
}

pub struct SvgEditor<H = widget::Standalone> {
    pub(super) host: H,
    /// Used when the host has none, so an app that builds its tree again
    /// can tell this editor from a widget given its old address.
    base: WidgetBase,
}

impl<H: EditorHost> SvgEditor<H> {
    pub fn with_host(host: H) -> Self {
        Self {
            host,
            base: WidgetBase::new(),
        }
    }
}

impl<H: EditorHost> Widget for SvgEditor<H> {
    fn type_name(&self) -> &'static str {
        self.host.type_name()
    }
    fn id(&self) -> Option<&str> {
        self.host.id()
    }
    fn bounds(&self) -> Rect {
        self.host.bounds()
    }
    fn set_bounds(&mut self, b: Rect) {
        self.host.set_bounds(b)
    }
    /// The host's own when it has one, so the two never differ.
    fn widget_base(&self) -> Option<&WidgetBase> {
        self.host.widget_base().or(Some(&self.base))
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        if self.host.widget_base().is_some() {
            self.host.widget_base_mut()
        } else {
            Some(&mut self.base)
        }
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn focus_id(&self) -> Option<u64> {
        self.host.focus_id()
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        self.host.children()
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        self.host.children_mut()
    }
    fn properties(&self) -> Vec<(&'static str, String)> {
        self.host.properties()
    }
    fn layout(&mut self, size: Size) -> Size {
        self.host.layout(size)
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        self.host.paint(ctx)
    }
    fn preview_event(&mut self, event: &Event) -> EventResult {
        self.host.preview_event(event)
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        Self::dispatch(&mut self.host, event)
    }
}
impl<H: EditorHost> SvgEditor<H> {
    pub fn dispatch(host: &mut H, event: &Event) -> EventResult {
        use EditorCommand::*;
        if let Some(result) = host.intercept(event) {
            return result;
        }
        match host.draft_input(event) {
            Response::Append(c) => host.append(c),
            Response::Handled => {}
            Response::Pass => match event {
                Event::MouseDown {
                    pos,
                    button,
                    modifiers,
                } => host.press(*pos, *button, modifiers),
                Event::MouseMove { pos } => {
                    if !host.motion(*pos) {
                        return EventResult::Ignored;
                    }
                }
                Event::MouseUp { pos, .. } => host.release(*pos),
                Event::KeyDown { key, modifiers } => {
                    let cmd = modifiers.ctrl || modifiers.meta;
                    let action = match key {
                        Key::Char('z' | 'Z') if cmd => {
                            if modifiers.shift {
                                Redo
                            } else {
                                Undo
                            }
                        }
                        Key::Char('y' | 'Y') if cmd => Redo,
                        Key::Char('c' | 'C') if cmd => Copy,
                        Key::Char('v' | 'V') if cmd => Paste,
                        Key::Char('a' | 'A') if cmd => SelectAll,
                        Key::Delete | Key::Backspace => Delete,
                        Key::Escape => Cancel,
                        _ => return host.fallback(event),
                    };
                    if !host.command(action) {
                        return EventResult::Ignored;
                    }
                }
                _ => return host.fallback(event),
            },
        }
        crate::animation::request_draw();
        EventResult::Consumed
    }
}

#[cfg(test)]
mod focus_tests;
