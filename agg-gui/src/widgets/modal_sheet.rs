//! ModalSheet — a modal panel over a dimming scrim, the SwiftUI-`.sheet` /
//! desktop-dialog presentation.
//!
//! Unlike [`Window`](super::window::Window) the sheet is not collapsible: it
//! is a surface that first shows centred over the app, fixed in size and
//! place unless it opts in to edge / corner resizing with
//! [`with_resizable`](ModalSheet::with_resizable) (see `modal_sheet/resize.rs`)
//! or to moving by its top strip with
//! [`with_drag_strip`](ModalSheet::with_drag_strip) (see `modal_sheet/drag.rs`),
//! with a translucent scrim blocking interaction with everything behind it.
//! Once the user moves or resizes it the panel keeps its place relative to
//! the host's top-left corner (as a desktop dialog stays put when its parent
//! window grows) and is kept inside the host. Place it as a late child of
//! the root [`Stack`](super::primitives::Stack) so it paints above the app; while
//! its visibility cell is `true`, `has_active_modal` routes all input to
//! the sheet subtree (the scrim swallows what the panel doesn't use) and
//! `Escape` closes it.
//!
//! # Keys nothing focused took
//!
//! A key the focused path left alone (or any key, with nothing focused in
//! the sheet) is first offered to the sheet's own content as an unconsumed
//! key (`on_unconsumed_key`, topmost first, as the [`App`](crate::App) does
//! for the whole tree when no modal shows), so a dialog page hears its own
//! accelerators (F5 to list a folder again) whatever has the keyboard.
//! Then come the default / cancel actions below, and then the sheet
//! swallows what is left: nothing behind the sheet hears it. A
//! [`with_key_passthrough`](ModalSheet::with_key_passthrough) sheet skips
//! its own pass, because the app's tree-wide pass that follows reaches its
//! content anyway, and a key is offered to each widget once.
//!
//! # Default / cancel actions
//!
//! Return / Enter that reaches the sheet unconsumed (focus is not on a
//! text input — those consume Enter) activates the sheet's **default
//! action**: the first visible content widget whose `WidgetBase` has
//! `default_action` set (a `Button::with_default_action()`), or the
//! closure from [`with_default_action`](ModalSheet::with_default_action).
//! Escape likewise runs the **cancel action** — a
//! `Button::with_cancel_action()` in the content or a
//! [`with_cancel_action`](ModalSheet::with_cancel_action) closure — and
//! only falls back to the plain close when neither is present. Because
//! keys are routed to the topmost active modal only, a stacked sheet's
//! default button never fires the one beneath it.
//!
//! A showing sheet OWNS Enter / Escape for its whole scope: while any
//! modal is active the [`App`](crate::App) skips the root-level
//! default / cancel dispatch entirely, so a sheet without a default
//! action still shadows the buttons behind it instead of firing them
//! under the scrim. That applies to
//! [`with_key_passthrough`](ModalSheet::with_key_passthrough) sheets too
//! — passthrough forwards ordinary keys to the app behind, never the
//! sheet's own Enter / Escape semantics.
//!
//! ```ignore
//! let visible = Rc::new(Cell::new(false));
//! let sheet = ModalSheet::new(Rc::clone(&visible), Box::new(content))
//!     .with_panel_size(Size::new(620.0, 420.0));
//! Stack::new().add(Box::new(app)).add(Box::new(sheet))
//! ```

use std::cell::Cell;
use std::rc::Rc;

use crate::access::{AccessNode, AccessRole};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key};
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::WidgetBase;
use crate::theme::current_visuals;
use crate::widget::{
    activate_action_at, cancel_action_path, default_action_path, dispatch_unconsumed_key, Widget,
};
use crate::widgets::window::chrome::{paint_chrome_shadow, ChromeStyle};

mod drag;
mod resize;

/// The gap a centred panel keeps on every side between itself and the host
/// bounds when its desired size doesn't fit. A panel the user moved keeps
/// none. Public so a host sizing something to match the panel (a remembered
/// size it wants the sheet to draw at exactly) need not copy the number;
/// [`ModalSheet::centred_room`] applies it.
pub const EDGE_MARGIN: f64 = 24.0;
const CORNER_R: f64 = 10.0;

/// A centered, fixed-size modal panel over a scrim. One content child.
pub struct ModalSheet {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>, // exactly 1: the content
    base: WidgetBase,
    visible: Rc<Cell<bool>>,
    /// Desired panel size; clamped to the available bounds at layout.
    panel_size: Size,
    /// The panel never shrinks below this, even when the host is smaller
    /// (the panel then overhangs the host, centred, and is clipped by it).
    min_panel_size: Size,
    /// Panel rect in local coordinates, computed each layout.
    panel: Rect,
    /// Dismiss on `Escape` (default true; SwiftUI's `.cancelAction`).
    escape_closes: bool,
    /// Let unhandled keys fall through to the app behind the sheet
    /// (default false). For sheets that measure live input — a latency
    /// calibration tapping along on the app's instrument keys.
    key_passthrough: bool,
    /// Invoked whenever the sheet closes itself (Escape). External
    /// closes (a Done button clearing the cell) don't route through
    /// this — wire those callbacks at the button.
    on_close: Option<Box<dyn Fn()>>,
    /// Closure-form default action (Enter); see the module docs. A
    /// `Button::with_default_action()` in the content takes precedence.
    default_action: Option<Box<dyn Fn()>>,
    /// Closure-form cancel action (Escape). When set, Escape runs it
    /// INSTEAD of closing the sheet — the action owns dismissal, exactly
    /// like the Cancel button it mirrors.
    cancel_action: Option<Box<dyn Fn()>>,
    /// Edge / corner resizing is on (default false; see `resize.rs`).
    resizable: bool,
    /// The edge drag in progress, if any.
    resize_drag: Option<resize::ResizeDrag>,
    /// Invoked with the new panel size whenever a user resize changes it.
    on_size_changed: Option<Box<dyn Fn(Size)>>,
    /// The host size of the last layout; a resize or move clamps against it.
    host_size: Size,
    /// Height of the top strip a press can move the panel by (0 = off;
    /// see `drag.rs`).
    drag_strip: f64,
    /// The move drag in progress, if any.
    move_drag: Option<drag::MoveDrag>,
    /// Where the user put the panel: its top-left corner's offset from the
    /// host's top-left, x rightward and y downward. `None` while centred.
    position: Option<Point>,
}

impl ModalSheet {
    pub fn new(visible: Rc<Cell<bool>>, content: Box<dyn Widget>) -> Self {
        Self {
            bounds: Rect::default(),
            children: vec![content],
            base: WidgetBase::new(),
            visible,
            panel_size: Size::new(480.0, 360.0),
            min_panel_size: Size::ZERO,
            panel: Rect::default(),
            escape_closes: true,
            key_passthrough: false,
            on_close: None,
            default_action: None,
            cancel_action: None,
            resizable: false,
            resize_drag: None,
            on_size_changed: None,
            host_size: Size::ZERO,
            drag_strip: 0.0,
            move_drag: None,
            position: None,
        }
    }

    /// Let unhandled keys reach the app behind the sheet (see
    /// `key_passthrough`). Enter / Escape stay the sheet's own: the
    /// root-level default / cancel action is suppressed while any modal
    /// is showing (see the module docs).
    pub fn with_key_passthrough(mut self, passthrough: bool) -> Self {
        self.key_passthrough = passthrough;
        self
    }

    /// Desired panel size (clamped to the host bounds minus a margin).
    pub fn with_panel_size(mut self, size: Size) -> Self {
        self.panel_size = size;
        self
    }

    /// The largest panel a centred sheet draws within a host of `available`
    /// size: the host less [`EDGE_MARGIN`] on every side, never negative. A
    /// desired size within this room draws at exactly that size (still at
    /// least [`min_panel_size`](Self::min_panel_size)); a larger one is
    /// clamped to it.
    pub fn centred_room(available: Size) -> Size {
        let margin = 2.0 * EDGE_MARGIN;
        Size::new(
            (available.width - margin).max(0.0),
            (available.height - margin).max(0.0),
        )
    }

    /// Replace the desired panel size on a built sheet — a host restoring a
    /// remembered size. Not reported to
    /// [`with_on_size_changed`](Self::with_on_size_changed).
    pub fn set_panel_size(&mut self, size: Size) {
        self.panel_size = size;
        crate::animation::request_draw();
    }

    /// The desired panel size (after any user resize).
    pub fn panel_size(&self) -> Size {
        self.panel_size
    }

    /// The panel's rect in sheet-local coordinates as of the last layout.
    pub fn panel_rect(&self) -> Rect {
        self.panel
    }

    /// Let the user resize the panel by dragging its edges and corners, as a
    /// desktop dialog window allows (default off). The edge (or the two
    /// edges) opposite the one dragged stays put while the dragged one
    /// follows the pointer; the panel never shrinks below
    /// [`with_min_panel_size`](Self::with_min_panel_size) and never grows
    /// past the host bounds.
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Object-safe counterpart of [`with_resizable`](Self::with_resizable).
    pub fn set_resizable(&mut self, resizable: bool) {
        self.resizable = resizable;
        if !resizable {
            self.resize_drag = None;
        }
    }

    /// Whether edge / corner resizing is on.
    pub fn is_resizable(&self) -> bool {
        self.resizable
    }

    /// Run `on_size_changed` with the new panel size each time a user resize
    /// changes it (every step of a drag), so a host can remember the size.
    pub fn with_on_size_changed(mut self, on_size_changed: impl Fn(Size) + 'static) -> Self {
        self.on_size_changed = Some(Box::new(on_size_changed));
        self
    }

    /// Object-safe counterpart of [`with_on_size_changed`](Self::with_on_size_changed).
    pub fn set_on_size_changed(&mut self, on_size_changed: impl Fn(Size) + 'static) {
        self.on_size_changed = Some(Box::new(on_size_changed));
    }

    /// Smallest panel size: the clamp to the host bounds stops here, as a
    /// desktop window's minimum size does (agg-sharp `DialogWindow.MinimumSize`).
    pub fn with_min_panel_size(mut self, size: Size) -> Self {
        self.min_panel_size = size;
        self
    }

    /// Object-safe counterpart of [`with_min_panel_size`](Self::with_min_panel_size)
    /// for a host that learns the minimum after building the sheet.
    pub fn set_min_panel_size(&mut self, size: Size) {
        self.min_panel_size = size;
    }

    /// The smallest panel size (see [`with_min_panel_size`](Self::with_min_panel_size)).
    pub fn min_panel_size(&self) -> Size {
        self.min_panel_size
    }

    /// Disable the default Escape-to-close behaviour.
    pub fn with_escape_closes(mut self, close: bool) -> Self {
        self.escape_closes = close;
        self
    }

    /// Run a callback when the sheet dismisses itself via Escape.
    pub fn with_on_close(mut self, on_close: impl Fn() + 'static) -> Self {
        self.on_close = Some(Box::new(on_close));
        self
    }

    /// Run `action` when Return / Enter reaches the sheet unconsumed and
    /// no content widget is marked `with_default_action()`. Mirrors
    /// SwiftUI's `.keyboardShortcut(.defaultAction)` on the sheet's
    /// primary button; the closure owns whatever dismissal it wants.
    pub fn with_default_action(mut self, action: impl Fn() + 'static) -> Self {
        self.default_action = Some(Box::new(action));
        self
    }

    /// Run `action` on Escape instead of the built-in close. The closure
    /// owns dismissal (typically it clears the visibility cell, exactly
    /// as the Cancel button's `on_click` does). A content widget marked
    /// `with_cancel_action()` is tried first; `with_on_close` is NOT
    /// invoked on this path because the sheet did not close itself.
    pub fn with_cancel_action(mut self, action: impl Fn() + 'static) -> Self {
        self.cancel_action = Some(Box::new(action));
        self
    }

    pub fn visibility_cell(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.visible)
    }

    fn close(&self) {
        self.visible.set(false);
        if let Some(on_close) = &self.on_close {
            on_close();
        }
        crate::animation::request_draw();
    }

    /// Activate the content widget at `path` (found by one of the
    /// `*_action_path` searches). Dispatches into the content child only,
    /// never back to the sheet, so a declining target can't re-enter
    /// this handler.
    fn activate_content(&mut self, path: &[usize]) -> bool {
        let Some((&first, rest)) = path.split_first() else {
            return false;
        };
        let Some(child) = self.children.get_mut(first) else {
            return false;
        };
        activate_action_at(child.as_mut(), rest).is_consumed()
    }

    /// A key reached the sheet unconsumed: offer it to the content's own
    /// unconsumed-key handlers (see the module docs). A passthrough sheet
    /// leaves that to the app's tree-wide pass.
    fn offer_key_to_content(&mut self, event: &Event) -> bool {
        let Event::KeyDown { key, modifiers } = event else {
            return false;
        };
        if self.key_passthrough {
            return false;
        }
        self.children
            .iter_mut()
            .any(|child| dispatch_unconsumed_key(child.as_mut(), key, *modifiers).is_consumed())
    }

    /// Enter reached the sheet: fire the default action if there is one.
    fn handle_enter(&mut self) -> bool {
        if let Some(path) = default_action_path(self, false) {
            if self.activate_content(&path) {
                return true;
            }
        }
        if let Some(action) = &self.default_action {
            action();
            crate::animation::request_draw();
            return true;
        }
        false
    }

    /// Escape reached the sheet: cancel-action widget, then closure, then
    /// the plain close.
    fn handle_escape(&mut self) -> bool {
        if let Some(path) = cancel_action_path(self, false) {
            if self.activate_content(&path) {
                return true;
            }
        }
        if let Some(action) = &self.cancel_action {
            action();
            crate::animation::request_draw();
            return true;
        }
        if self.escape_closes {
            self.close();
            return true;
        }
        false
    }
}

impl Widget for ModalSheet {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "ModalSheet"
    }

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
        Some(&self.base)
    }

    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }

    fn is_visible(&self) -> bool {
        self.visible.get()
    }

    /// The inspector's `visible` row: sets the shared visibility cell.
    fn try_set_visible(&mut self, visible: bool) -> bool {
        self.visible.set(visible);
        true
    }

    fn has_active_modal(&self) -> bool {
        self.visible.get()
    }

    fn modal_keeps_focus(&self) -> bool {
        true
    }

    /// A dialog that, while it shows, hides everything behind it from a screen
    /// reader too. It draws no title, so the app names it (`with_access_name`).
    fn access_node(&self) -> Option<AccessNode> {
        Some(
            AccessNode::new(AccessRole::Dialog)
                .with_modal(self.has_active_modal())
                .with_bounds(self.panel),
        )
    }

    /// Edge / corner grab bands (and a drag in progress) take the pointer
    /// before the content beneath them.
    fn claims_pointer_exclusively(&self, local_pos: Point) -> bool {
        self.is_resizing() || self.resize_dir_at(local_pos).is_some()
    }

    fn layout(&mut self, available: Size) -> Size {
        if !self.visible.get() {
            self.bounds = Rect::new(0.0, 0.0, 0.0, 0.0);
            return Size::new(0.0, 0.0);
        }
        self.host_size = available;
        // A panel the user placed may fill the host; a centred one keeps
        // the edge margin around it.
        let room = if self.position.is_some() {
            available
        } else {
            Self::centred_room(available)
        };
        let w = self
            .panel_size
            .width
            .min(room.width)
            .max(self.min_panel_size.width)
            .max(0.0);
        let h = self
            .panel_size
            .height
            .min(room.height)
            .max(self.min_panel_size.height)
            .max(0.0);
        self.panel = self.place_panel(available, Size::new(w, h));
        if let Some(child) = self.children.first_mut() {
            child.layout(Size::new(w, h));
            child.set_bounds(self.panel);
        }
        self.bounds = Rect::new(0.0, 0.0, available.width, available.height);
        available
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        if !self.visible.get() {
            return;
        }
        let v = current_visuals();

        // Scrim: dim everything behind the sheet.
        ctx.set_fill_color(Color::rgba(0.0, 0.0, 0.0, 0.20));
        ctx.begin_path();
        ctx.rect(0.0, 0.0, self.bounds.width, self.bounds.height);
        ctx.fill();

        // Panel chrome: shadow + rounded body + hairline border.
        let style = ChromeStyle {
            corner_radius: CORNER_R,
            ..ChromeStyle::from_visuals(&v)
        };
        ctx.save();
        ctx.translate(self.panel.x, self.panel.y);
        paint_chrome_shadow(ctx, self.panel.width, self.panel.height, &style);
        ctx.set_fill_color(v.window_fill);
        ctx.begin_path();
        ctx.rounded_rect(0.0, 0.0, self.panel.width, self.panel.height, CORNER_R);
        ctx.fill();
        ctx.set_stroke_color(v.window_stroke);
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.rounded_rect(
            0.5,
            0.5,
            self.panel.width - 1.0,
            self.panel.height - 1.0,
            CORNER_R,
        );
        ctx.stroke();
        ctx.restore();
    }

    /// A move drag in progress takes the pointer before the content the
    /// press landed on, which would otherwise see the moves first.
    fn preview_event(&mut self, event: &Event) -> EventResult {
        if !self.visible.get() || !self.is_moving() {
            return EventResult::Ignored;
        }
        self.move_event(event).unwrap_or(EventResult::Ignored)
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        if !self.visible.get() {
            return EventResult::Ignored;
        }
        if let Some(result) = self.resize_event(event) {
            return result;
        }
        if let Some(result) = self.move_event(event) {
            return result;
        }
        match event {
            // Scrim: swallow pointer input the panel content didn't take,
            // so nothing behind the sheet reacts (no click-outside close —
            // matching macOS sheets).
            Event::MouseDown { .. } | Event::MouseUp { .. } | Event::MouseWheel { .. } => {
                EventResult::Consumed
            }
            Event::KeyDown { .. } if self.offer_key_to_content(event) => EventResult::Consumed,
            Event::KeyDown {
                key: Key::Escape, ..
            } if self.handle_escape() => EventResult::Consumed,
            Event::KeyDown {
                key: Key::Enter, ..
            } if self.handle_enter() => EventResult::Consumed,
            // Tab goes on to the app, which moves focus within the sheet.
            Event::KeyDown { key: Key::Tab, .. } => EventResult::Ignored,
            // Swallow every other key the panel content didn't take:
            // keystrokes must not fall through to shortcut handlers
            // behind the sheet (a piano app's key-to-note routing, say).
            Event::KeyDown { .. } | Event::KeyUp { .. } if !self.key_passthrough => {
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }
}
