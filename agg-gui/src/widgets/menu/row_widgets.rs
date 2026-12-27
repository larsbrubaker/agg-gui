//! Widgets hosted in popup-menu rows.
//!
//! A [`super::MenuItem::widget_row`] entry reserves a row of a given height;
//! the widget that fills it is registered on the owning [`super::PopupMenu`]
//! under the row's id and stored here.  The menu geometry
//! ([`super::geometry::stack_layout`]) places the row like any other; this
//! module lays the widget out into that row, paints it, and routes pointer
//! events to it with the framework's standard hit-test + bubble dispatch,
//! including hover-leave and press capture (a drag that starts in a row
//! widget keeps going to it until release).
//! Keys reach a keyboard-focusable row while it is highlighted, and the
//! menu's text entry ([`super::MenuItem::takes_text`]) gets typing and
//! Escape wherever the highlight is and keeps the focus while the menu is
//! open ([`RowWidgets::key_down`], [`RowWidgets::sync_focus`]).
//!
//! The store is shared behind `Rc<RefCell<…>>` so `PopupMenu` stays `Clone`
//! (clones share the same widgets).

use std::cell::RefCell;
use std::rc::Rc;

use crate::access::{describe, AccessAction, AccessActionKind, AccessNode, AccessRole, Identity};
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::geometry::{Point, Rect, Size};
use crate::widget::{
    deliver_action_from, dispatch_event_dyn, hit_test_subtree, paint_subtree, Widget,
};

use super::geometry::{contains, item_at_path, PopupLayout};
use super::model::MenuEntry;

struct RowWidget {
    id: usize,
    widget: Box<dyn Widget>,
    /// Hit path inside the widget from the last pointer event (for
    /// hover-leave delivery).
    hover_path: Option<Vec<usize>>,
}

/// Row id + hit path inside its widget.
type Capture = (usize, Vec<usize>);

/// Row widgets of one popup menu, keyed by [`super::MenuWidgetRow::id`].
#[derive(Clone, Default)]
pub(super) struct RowWidgets {
    rows: Rc<RefCell<Vec<RowWidget>>>,
    /// Row id + hit path of the widget that took the last press.
    captured: Rc<RefCell<Option<Capture>>>,
    /// The keyboard-focusable row that last got [`Event::FocusGained`].
    focused: Rc<std::cell::Cell<Option<usize>>>,
}

impl RowWidgets {
    pub(super) fn is_empty(&self) -> bool {
        self.rows.borrow().is_empty()
    }

    pub(super) fn set(&self, id: usize, widget: Box<dyn Widget>) {
        let mut rows = self.rows.borrow_mut();
        match rows.iter_mut().find(|r| r.id == id) {
            Some(row) => {
                row.widget = widget;
                row.hover_path = None;
                // The new widget has not been told it has the focus: the next
                // sync hands it out afresh.
                if self.focused.get() == Some(id) {
                    self.focused.set(None);
                }
            }
            None => rows.push(RowWidget {
                id,
                widget,
                hover_path: None,
            }),
        }
    }

    pub(super) fn remove(&self, id: usize) -> Option<Box<dyn Widget>> {
        let mut rows = self.rows.borrow_mut();
        let idx = rows.iter().position(|r| r.id == id)?;
        Some(rows.remove(idx).widget)
    }

    pub(super) fn next_free_id(&self) -> usize {
        self.rows
            .borrow()
            .iter()
            .map(|r| r.id + 1)
            .max()
            .unwrap_or(0)
    }

    /// Run `f` on the widget registered under `id`.
    pub(super) fn with<R>(&self, id: usize, f: impl FnOnce(&mut dyn Widget) -> R) -> Option<R> {
        let mut rows = self.rows.borrow_mut();
        let row = rows.iter_mut().find(|r| r.id == id)?;
        Some(f(row.widget.as_mut()))
    }

    /// What the widget under `id` says of itself to an assistive technology,
    /// under the name the app gave it; `None` when it says nothing and does not
    /// take the keyboard (`takes_keys` says the row does, whatever the widget
    /// answers). Only the widget itself, or the one it wraps
    /// ([`spoken_for`]): not its other children or the parts it draws.
    pub(super) fn access_node(&self, id: usize, takes_keys: bool) -> Option<AccessNode> {
        let rows = self.rows.borrow();
        let host = rows.iter().find(|r| r.id == id)?.widget.as_ref();
        let (_, widget) = spoken_for(host);
        if !host.is_visible() || !widget.is_visible() {
            return None;
        }
        let mut node = describe(widget)
            .or_else(|| takes_keys.then(|| AccessNode::new(AccessRole::Unknown)))?;
        // The name an app gave the wrapper, until its field has it.
        node.name = node.name.or_else(|| describe(host)?.name);
        // Its click opens an edit, but a row is not sent the digits typed.
        if node.role == AccessRole::SpinButton {
            node.actions.retain(|a| *a != AccessActionKind::Click);
        }
        node.disabled |= !host.is_enabled() || !widget.is_enabled();
        node.virtual_children.clear();
        node.active_child = None;
        node.bounds = None;
        Some(node)
    }

    /// Where the widget that speaks for the row `id` ([`spoken_for`]) has its
    /// origin when the row is at `rect`, in whose space the answer is.
    pub(super) fn origin_in(&self, id: usize, rect: Rect) -> Option<Point> {
        let rows = self.rows.borrow();
        let host = rows.iter().find(|r| r.id == id)?.widget.as_ref();
        let size = host.bounds();
        let placed = placed(Size::new(size.width, size.height), rect);
        let mut at = Point::new(placed.x, placed.y);
        let mut widget = host;
        for index in spoken_for(host).0 {
            widget = widget.children().get(index)?.as_ref();
            let bounds = widget.bounds();
            at = Point::new(at.x + bounds.x, at.y + bounds.y);
        }
        Some(at)
    }

    /// Which widget is under `id`, to tell it from one put there later.
    pub(super) fn identity(&self, id: usize) -> Option<Identity> {
        let rows = self.rows.borrow();
        let row = rows.iter().find(|r| r.id == id)?;
        Some(Identity::of(row.widget.as_ref()))
    }

    /// Hand an assistive technology's `action` to the widget under `id`;
    /// returns whether it was done.
    pub(super) fn perform_access_action(&self, id: usize, action: &AccessAction) -> bool {
        self.with(id, |w| {
            let (path, _) = spoken_for(w);
            deliver_action_from(w, &path, action, None)
        })
        .unwrap_or(false)
    }

    /// Forget hover / capture (the menu closed or reopened).
    pub(super) fn reset_interaction(&self) {
        *self.captured.borrow_mut() = None;
        for row in self.rows.borrow_mut().iter_mut() {
            row.hover_path = None;
        }
    }

    /// The press a row widget took ended without a release; `None` when none
    /// had one.
    pub(super) fn capture_lost(&self) -> Option<EventResult> {
        let (id, path) = self.captured.borrow_mut().take()?;
        let mut rows = self.rows.borrow_mut();
        let row = rows.iter_mut().find(|row| row.id == id)?;
        let lost = Event::MouseCaptureLost;
        Some(deliver(row.widget.as_mut(), &path, &lost, Point::ORIGIN).max_consumed())
    }

    /// Lay out and paint every visible row widget of `layout`.
    pub(super) fn paint_level(
        &self,
        ctx: &mut dyn DrawCtx,
        items: &[MenuEntry],
        layout: &PopupLayout,
    ) {
        let mut rows = self.rows.borrow_mut();
        for (id, rect) in widget_rows(items, std::slice::from_ref(layout)) {
            if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                place(row.widget.as_mut(), rect);
                // `paint_subtree` paints in the widget's local space; the
                // parent's translate-by-bounds is ours to do.
                let b = row.widget.bounds();
                ctx.save();
                ctx.translate(b.x, b.y);
                paint_subtree(row.widget.as_mut(), ctx);
                ctx.restore();
            }
        }
    }

    /// Hands a key press to a row widget before the menu sees it, `Some` when
    /// the widget consumed it. The text entry ([`super::MenuItem::takes_text`])
    /// gets typing, Escape and composition ([`Event::ImePreedit`]) wherever
    /// the highlight is, and every key but Up and Down while the highlight
    /// (`hover`) is on it; any other keyboard-focusable row the highlight is
    /// on gets Left, Right, Enter and Space (Space before the text entry).
    pub(super) fn key_down(
        &self,
        items: &[MenuEntry],
        hover: Option<&[usize]>,
        event: &Event,
    ) -> Option<EventResult> {
        let text = text_row(items);
        let row = match event {
            Event::TextInput { .. } | Event::ImePreedit { .. } => text.map(|(_, id)| id)?,
            Event::KeyDown { key, modifiers } => {
                let on_text = text.filter(|(index, _)| hover == Some(&[*index][..]));
                // Space on another highlighted keyboard-focusable row is that
                // row's (a toggle), not typing.
                let other_focusable = hover
                    .and_then(|path| focusable_row(items, path))
                    .filter(|_| on_text.is_none());
                if let Some((_, id)) = on_text {
                    if matches!(key, Key::ArrowUp | Key::ArrowDown) {
                        return None;
                    }
                    id
                } else if let Some(id) = other_focusable.filter(|_| *key == Key::Char(' ')) {
                    id
                } else if let Some((_, id)) = text.filter(|_| is_typing(key, *modifiers)) {
                    id
                } else {
                    if !matches!(
                        key,
                        Key::ArrowLeft | Key::ArrowRight | Key::Enter | Key::Char(' ')
                    ) {
                        return None;
                    }
                    focusable_row(items, hover?)?
                }
            }
            _ => return None,
        };
        let result = self.with(row, |w| w.on_event(event))?;
        result.is_consumed().then_some(result)
    }

    /// Sends [`Event::FocusLost`] / [`Event::FocusGained`] as the focus moves
    /// between rows: the keyboard-focusable row the highlight (`hover`) is on,
    /// else the menu's text entry, which keeps the focus while nothing else
    /// has it.
    pub(super) fn sync_focus(&self, items: &[MenuEntry], hover: Option<&[usize]>) {
        let now = hover
            .and_then(|path| focusable_row(items, path))
            .or_else(|| text_row(items).map(|(_, id)| id));
        let before = self.focused.replace(now);
        if before == now {
            return;
        }
        if let Some(id) = before {
            self.with(id, |w| w.on_event(&Event::FocusLost));
        }
        if let Some(id) = now {
            self.with(id, |w| w.on_event(&Event::FocusGained));
        }
        crate::animation::request_draw();
    }

    /// Whether a widget in a row of `items` has an ongoing draw need (a
    /// focused field's caret blink).
    pub(super) fn needs_draw(&self, items: &[MenuEntry]) -> bool {
        let shown = row_ids(items);
        self.rows
            .borrow()
            .iter()
            .any(|r| shown.contains(&r.id) && r.widget.needs_draw())
    }

    /// The earliest next draw a widget in a row of `items` asks for.
    pub(super) fn next_draw_deadline(&self, items: &[MenuEntry]) -> Option<web_time::Instant> {
        let shown = row_ids(items);
        self.rows
            .borrow()
            .iter()
            .filter(|r| shown.contains(&r.id))
            .filter_map(|r| r.widget.next_draw_deadline())
            .min()
    }

    /// Whether the menu's text entry has the focus.
    pub(super) fn text_entry_focused(&self, items: &[MenuEntry]) -> bool {
        text_row(items).is_some_and(|(_, id)| self.focused.get() == Some(id))
    }

    /// Takes the focus from the row that has it, sending it
    /// [`Event::FocusLost`] (the menu closed: the next open hands the focus
    /// out afresh).
    pub(super) fn forget_focus(&self) {
        if let Some(id) = self.focused.take() {
            self.with(id, |w| w.on_event(&Event::FocusLost));
        }
    }

    /// The tooltip of the row widget (or the widget inside it) under `pointer`, in the menu's
    /// space: the deepest [`Widget::tooltip_text`] along the hit path, with a key naming it
    /// (the row's id, then the hit path) for the tooltip controller. Row widgets live outside
    /// the root widget tree, so the central tooltip pass never sees them.
    pub(super) fn tip_at(
        &self,
        items: &[MenuEntry],
        layouts: &[PopupLayout],
        pointer: Point,
    ) -> Option<(Vec<usize>, String)> {
        let visible = widget_rows(items, layouts);
        let (id, _) = visible.iter().find(|(_, rect)| contains(*rect, pointer))?;
        let rows = self.rows.borrow();
        let row = rows.iter().find(|r| r.id == *id)?;
        let path = hit_test_subtree(row.widget.as_ref(), local(row.widget.as_ref(), pointer))?;
        let mut widget: &dyn Widget = row.widget.as_ref();
        let mut tip = widget.tooltip_text();
        for &index in &path {
            widget = widget.children().get(index)?.as_ref();
            if let Some(text) = widget.tooltip_text() {
                tip = Some(text);
            }
        }
        let mut key = vec![*id];
        key.extend(path);
        tip.map(|text| (key, text.to_string()))
    }

    /// Route a pointer event to the row widgets.  Returns `Some` when the
    /// event belongs to a row widget and the menu must not handle it;
    /// `None` lets the menu handle it as usual (a `MouseMove` is delivered
    /// to the widgets *and* returned as `None` so the menu still updates its
    /// own hover / submenu state).
    pub(super) fn route(
        &self,
        items: &[MenuEntry],
        layouts: &[PopupLayout],
        event: &Event,
    ) -> Option<EventResult> {
        let pos = pointer_pos(event)?;
        let visible = widget_rows(items, layouts);
        let mut rows = self.rows.borrow_mut();

        // A press that started in a row widget owns the pointer until release.
        let captured = self.captured.borrow().clone();
        if let Some((id, path)) = captured {
            if let Some((row, rect)) = find(&mut rows, &visible, id) {
                place(row.widget.as_mut(), rect);
                let result = deliver(row.widget.as_mut(), &path, event, pos);
                if matches!(event, Event::MouseUp { .. }) {
                    *self.captured.borrow_mut() = None;
                    let p = local(row.widget.as_ref(), pos);
                    row.hover_path = hit_test_subtree(row.widget.as_ref(), p);
                }
                return Some(result.max_consumed());
            }
            *self.captured.borrow_mut() = None;
        }

        let under = visible
            .iter()
            .find(|(_, rect)| contains(*rect, pos))
            .copied();

        // Hover-leave: the widget the pointer was last over gets a move at
        // the new (outside) position so it can drop its hover state.
        for row in rows.iter_mut() {
            if under.is_some_and(|(id, _)| id == row.id) {
                continue;
            }
            if let Some(path) = row.hover_path.take() {
                if visible.iter().any(|(id, _)| *id == row.id) {
                    let leave = Event::MouseMove { pos };
                    deliver(row.widget.as_mut(), &path, &leave, pos);
                }
            }
        }

        let (id, rect) = under?;
        let row = rows.iter_mut().find(|r| r.id == id)?;
        place(row.widget.as_mut(), rect);
        let p = local(row.widget.as_ref(), pos);
        let path = hit_test_subtree(row.widget.as_ref(), p).unwrap_or_default();
        let result = deliver(row.widget.as_mut(), &path, event, pos);
        row.hover_path = Some(path.clone());
        match event {
            Event::MouseMove { .. } => None,
            Event::MouseDown { .. } => {
                if text_row(items).is_some_and(|(_, text_id)| text_id == id) {
                    // A tap on the search field raises a keyboard that is
                    // down (`App` decides, knowing what pressed).
                    crate::widgets::on_screen_keyboard::note_modal_text_entry_press();
                }
                *self.captured.borrow_mut() = Some((id, path));
                Some(result.max_consumed())
            }
            _ => Some(result.max_consumed()),
        }
    }
}

/// The widget that says what `host` is, and the path to it: `host`, or the
/// field a number box or a named wrapper has as its only child, where `host`
/// says nothing itself.
fn spoken_for(host: &dyn Widget) -> (Vec<usize>, &dyn Widget) {
    let (mut path, mut widget) = (Vec::new(), host);
    while widget.access_node().is_none() && !widget.is_focusable() {
        let [child] = widget.children() else {
            return (Vec::new(), host);
        };
        path.push(0);
        widget = child.as_ref();
    }
    (path, widget)
}

trait MaxConsumed {
    fn max_consumed(self) -> EventResult;
}

impl MaxConsumed for EventResult {
    /// Inside the menu every pointer event is consumed (the menu is modal);
    /// keep a widget's own consuming result so its redraw request survives.
    fn max_consumed(self) -> EventResult {
        if self.is_consumed() {
            self
        } else {
            EventResult::Consumed
        }
    }
}

/// `(row id, row rect)` for every widget row visible in `layouts`.
fn widget_rows(items: &[MenuEntry], layouts: &[PopupLayout]) -> Vec<(usize, Rect)> {
    let mut out = Vec::new();
    for layout in layouts {
        for row in &layout.rows {
            let Some(idx) = row.item_index else {
                continue;
            };
            let mut path = layout.path_prefix.clone();
            path.push(idx);
            if let Some(w) = item_at_path(items, &path).and_then(|item| item.widget_row) {
                out.push((w.id, row.rect));
            }
        }
    }
    out
}

/// The top-level index and row id of the menu's text entry: its first
/// [`super::MenuItem::takes_text`] row.
pub(super) fn text_row(items: &[MenuEntry]) -> Option<(usize, usize)> {
    items
        .iter()
        .enumerate()
        .find_map(|(index, entry)| match entry {
            MenuEntry::Item(item) => item
                .widget_row
                .filter(|row| row.takes_text)
                .map(|row| (index, row.id)),
            _ => None,
        })
}

/// The ids of the widget rows in `items` and their submenus.
fn row_ids(items: &[MenuEntry]) -> Vec<usize> {
    let mut ids = Vec::new();
    for entry in items {
        if let MenuEntry::Item(item) = entry {
            ids.extend(item.widget_row.map(|row| row.id));
            ids.extend(row_ids(&item.submenu));
        }
    }
    ids
}

/// Whether `key` is typing for a text entry: a character (Space included)
/// with no Ctrl, Alt or Meta, Backspace, Delete, or Escape (which a text
/// entry may take to clear itself before the menu closes).
fn is_typing(key: &Key, modifiers: Modifiers) -> bool {
    match key {
        Key::Char(_) => !(modifiers.ctrl || modifiers.alt || modifiers.meta),
        Key::Backspace | Key::Delete | Key::Escape => true,
        _ => false,
    }
}

/// The id of the keyboard-focusable widget row at `path`.
fn focusable_row(items: &[MenuEntry], path: &[usize]) -> Option<usize> {
    item_at_path(items, path)
        .and_then(|item| item.widget_row)
        .filter(|row| row.keyboard_focus)
        .map(|row| row.id)
}

fn find<'a>(
    rows: &'a mut [RowWidget],
    visible: &[(usize, Rect)],
    id: usize,
) -> Option<(&'a mut RowWidget, Rect)> {
    let rect = visible.iter().find(|(v, _)| *v == id)?.1;
    let row = rows.iter_mut().find(|r| r.id == id)?;
    Some((row, rect))
}

/// Lay `widget` out with the row's size and place it at the row's left edge,
/// vertically centred (a stretching widget fills the row).
fn place(widget: &mut dyn Widget, rect: Rect) {
    let size = widget.layout(Size::new(rect.width, rect.height));
    widget.set_bounds(placed(size, rect));
}

/// Where a widget of `size` goes in the row at `rect`.
fn placed(size: Size, rect: Rect) -> Rect {
    let w = size.width.min(rect.width);
    let h = size.height.min(rect.height);
    Rect::new(rect.x, rect.y + (rect.height - h) * 0.5, w, h)
}

/// `pos` (menu space) in the local coordinates of a placed row widget.
fn local(widget: &dyn Widget, pos: Point) -> Point {
    let b = widget.bounds();
    Point::new(pos.x - b.x, pos.y - b.y)
}

/// Dispatch `event` (menu-space `pos`) along `path` inside the row widget.
fn deliver(widget: &mut dyn Widget, path: &[usize], event: &Event, pos: Point) -> EventResult {
    let p = local(widget, pos);
    dispatch_event_dyn(widget, path, &with_pos(event, p), p)
}

fn pointer_pos(event: &Event) -> Option<Point> {
    match event {
        Event::MouseMove { pos }
        | Event::MouseDown { pos, .. }
        | Event::MouseUp { pos, .. }
        | Event::MouseWheel { pos, .. } => Some(*pos),
        _ => None,
    }
}

fn with_pos(event: &Event, pos: Point) -> Event {
    match event {
        Event::MouseMove { .. } => Event::MouseMove { pos },
        Event::MouseDown {
            button, modifiers, ..
        } => Event::MouseDown {
            pos,
            button: *button,
            modifiers: *modifiers,
        },
        Event::MouseUp {
            button, modifiers, ..
        } => Event::MouseUp {
            pos,
            button: *button,
            modifiers: *modifiers,
        },
        Event::MouseWheel {
            delta_y,
            delta_x,
            modifiers,
            ..
        } => Event::MouseWheel {
            pos,
            delta_y: *delta_y,
            delta_x: *delta_x,
            modifiers: *modifiers,
        },
        other => other.clone(),
    }
}
