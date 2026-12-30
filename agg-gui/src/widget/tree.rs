//! Widget-tree traversal helpers: dirty marking and hit-test path lookup.
//!
//! [`mark_async_state_dependents_dirty`] is called by `App::paint` after
//! off-event-path async work finishes (font load, image decode) or idle work
//! is queued; [`mark_subtree_dirty`] marks a whole subtree. The hit-test family —
//! [`hit_test_subtree`], [`active_modal_path`], [`global_overlay_hit_path`]
//! — returns a `Vec<usize>` path of child indices identifying the deepest
//! widget that claims a position; the App event router uses that path to
//! dispatch mouse events to the right subtree; a wheel, a two-finger gesture
//! or a file drop walks it as [`HitFor::ScrollZoomAndDrops`], passing through the subtrees that
//! [`Widget::passes_scroll_zoom_and_drops`]. Routed dispatch offers the
//! event to each ancestor's `preview_event` root-first before delivering it
//! to the target and bubbling it back up; during each preview,
//! [`previewed_child`](super::previewed_child) names the child the event goes
//! into next (`preview_route.rs`). The dispatch family keeps
//! [`event_root`](super::event_root)'s local → root stack in step with the
//! path it walks, so handlers can ask where they sit in root space.
//!
//! # Coordinate system
//!
//! All positions in this module are **logical Y-up**, origin at the
//! bottom-left, expressed in the receiving widget's own local space (the
//! caller has already subtracted ancestor `bounds().x/y`). The App
//! pre-converts platform Y-down input coordinates via `App::flip_y`
//! before calling in — do not flip Y here.

use super::event_root;
use super::*;

/// Map a point from a parent's local space into the local space of its child
/// at index `idx`, honouring the parent's optional
/// [`Widget::child_transform`](crate::widget::Widget::child_transform).
///
/// The child transform (if any) is inverted first — it maps child→parent, so
/// its inverse maps the incoming parent-local point back into child space —
/// and only then is the child's `bounds()` offset removed.  Bounds are thus
/// interpreted *inside* the transform, matching how [`paint_subtree`] applies
/// the transform to the whole child group before translating per child.
pub(crate) fn child_local_pos(
    parent: &dyn Widget,
    child_bounds: Rect,
    pos_in_parent: Point,
) -> Point {
    let mut x = pos_in_parent.x;
    let mut y = pos_in_parent.y;
    if let Some(t) = parent.child_transform() {
        t.inverse_transform(&mut x, &mut y);
    }
    Point::new(x - child_bounds.x, y - child_bounds.y)
}

/// Recursively call `mark_dirty` on `widget` and every descendant in
/// `children()`, whatever each answers to
/// [`Widget::depends_on_async_state`]: for a caller that must re-raster a
/// whole subtree. [`App::paint`](crate::App::paint)'s async-state walk
/// leaves alone the widgets that opt out instead.
pub fn mark_subtree_dirty(widget: &mut dyn Widget) {
    widget.mark_dirty();
    for child in widget.children_mut().iter_mut() {
        mark_subtree_dirty(child.as_mut());
    }
}

/// The walk `App::paint` runs when the async-state epoch
/// ([`crate::animation::async_state_epoch`]) moved since its last paint: an
/// image load (or other async source) finished outside the event-dispatch
/// path that marks widgets dirty as an event bubbles, or idle work was
/// queued. Calls `mark_dirty` on every widget whose
/// [`Widget::depends_on_async_state`] says that can stale its retained
/// pixels, at the top of the frame, so freshly-arrived data never lands in a
/// stale cache. The children of a widget that answers `false` are still
/// visited: its answer covers its own cache only.
pub(crate) fn mark_async_state_dependents_dirty(widget: &mut dyn Widget) {
    if widget.depends_on_async_state() {
        widget.mark_dirty();
    }
    for child in widget.children_mut().iter_mut() {
        mark_async_state_dependents_dirty(child.as_mut());
    }
}

/// Walk the subtree rooted at `widget` and return the path (list of child
/// indices) to the deepest widget that passes `hit_test` at `local_pos`.
///
/// `local_pos` is expressed in `widget`'s coordinate space (not including
/// `widget.bounds().x/y` — the caller has already accounted for that).
///
/// Returns `Some(vec![])` if `widget` itself is hit but no child is.
/// Returns `None` if nothing is hit.
pub fn hit_test_subtree(widget: &dyn Widget, local_pos: Point) -> Option<Vec<usize>> {
    hit_test_routed(widget, local_pos, HitFor::Pointer)
}

/// What a hit test routes. A wheel, a two-finger gesture or a file drag/drop
/// passes through every
/// subtree whose root [`Widget::passes_scroll_zoom_and_drops`]; anything else
/// stops at the topmost widget that hits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HitFor {
    /// Presses, hover, touch: every widget that hits can take it.
    Pointer,
    /// Scrolling and zooming (the wheel, a trackpad pinch, a two-finger
    /// touch gesture's start) and file drags and drops.
    ScrollZoomAndDrops,
}

/// [`hit_test_subtree`] for the events `hit_for` names: the one walk both
/// routes share, a wheel or a drop skipping the subtrees that pass them as
/// if their `hit_test` were false.
pub(crate) fn hit_test_routed(
    widget: &dyn Widget,
    local_pos: Point,
    hit_for: HitFor,
) -> Option<Vec<usize>> {
    if !widget.is_visible() || !widget.hit_test(local_pos) {
        return None;
    }
    if hit_for == HitFor::ScrollZoomAndDrops && widget.passes_scroll_zoom_and_drops() {
        return None;
    }
    // Let overlays (e.g. a floating scrollbar) claim the pointer before any
    // child that happens to cover the same pixels, and let a disabled scope
    // swallow the pointer so clicks never reach its (non-interactive) children.
    if widget.claims_pointer_exclusively(local_pos) || widget.blocks_child_interaction() {
        return Some(vec![]);
    }
    // Check children in reverse order (last drawn = topmost = highest priority).
    for (i, child) in widget.children().iter().enumerate().rev() {
        let child_local = child_local_pos(widget, child.bounds(), local_pos);
        if let Some(mut sub_path) = hit_test_routed(child.as_ref(), child_local, hit_for) {
            sub_path.insert(0, i);
            return Some(sub_path);
        }
    }
    Some(vec![]) // hit this widget, no child claimed it
}

/// Return the path to the topmost active modal subtree, ignoring normal
/// hit-testing bounds. Modal overlays paint at app level, so their event
/// routing must also bypass regular child clipping/window hit regions.
pub fn active_modal_path(widget: &dyn Widget) -> Option<Vec<usize>> {
    if !widget.is_visible() {
        return None;
    }
    for (i, child) in widget.children().iter().enumerate().rev() {
        if let Some(mut sub_path) = active_modal_path(child.as_ref()) {
            sub_path.insert(0, i);
            return Some(sub_path);
        }
    }
    if widget.has_active_modal() {
        Some(vec![])
    } else {
        None
    }
}

/// Return the path to the topmost showing dialog, the widget Tab must stay in:
/// an active modal that answers [`Widget::modal_keeps_focus`]. Found in the
/// order of [`active_modal_path`], past any open popup inside the dialog.
pub(crate) fn focus_scope_path(widget: &dyn Widget) -> Option<Vec<usize>> {
    if !widget.is_visible() {
        return None;
    }
    for (i, child) in widget.children().iter().enumerate().rev() {
        if let Some(mut sub_path) = focus_scope_path(child.as_ref()) {
            sub_path.insert(0, i);
            return Some(sub_path);
        }
    }
    (widget.has_active_modal() && widget.modal_keeps_focus()).then(Vec::new)
}

/// Path to the first visible widget, in depth-first paint order, that
/// answers `true` to `pred`. Subtrees that own an active modal are skipped
/// when `skip_modals` is set — the `App` uses that for the root-level
/// default/cancel action so a showing sheet's buttons (already offered the
/// key by the sheet itself) are never fired twice.
fn find_action_path(
    widget: &dyn Widget,
    pred: &dyn Fn(&dyn Widget) -> bool,
    skip_modals: bool,
) -> Option<Vec<usize>> {
    if !widget.is_visible() || (skip_modals && widget.has_active_modal()) {
        return None;
    }
    if pred(widget) {
        return Some(vec![]);
    }
    for (i, child) in widget.children().iter().enumerate() {
        if let Some(mut sub) = find_action_path(child.as_ref(), pred, skip_modals) {
            sub.insert(0, i);
            return Some(sub);
        }
    }
    None
}

/// Path to the first visible widget whose `WidgetBase` has
/// [`default_action`](crate::layout_props::WidgetBase::default_action)
/// set, or `None`. See `find_action_path` for `skip_modals`.
pub fn default_action_path(widget: &dyn Widget, skip_modals: bool) -> Option<Vec<usize>> {
    find_action_path(
        widget,
        &|w| w.widget_base().is_some_and(|b| b.default_action),
        skip_modals,
    )
}

/// Path to the first visible widget whose `WidgetBase` has
/// [`cancel_action`](crate::layout_props::WidgetBase::cancel_action) set,
/// or `None`.
pub fn cancel_action_path(widget: &dyn Widget, skip_modals: bool) -> Option<Vec<usize>> {
    find_action_path(
        widget,
        &|w| w.widget_base().is_some_and(|b| b.cancel_action),
        skip_modals,
    )
}

/// Activate the widget at `path` as a keyboard default/cancel action by
/// dispatching an `Enter` key-down to it (a `Button` fires its click and
/// consumes it). Returns the dispatch result — `Ignored` when the target
/// is disabled or otherwise declined — so the caller can fall back.
pub fn activate_action_at(root: &mut dyn Widget, path: &[usize]) -> EventResult {
    let event = Event::KeyDown {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    };
    dispatch_event_dyn(root, path, &event, Point::ORIGIN)
}

/// Return the topmost widget whose app-level overlay contains `local_pos`.
///
/// This intentionally ignores ancestor `hit_test` bounds while descending:
/// global overlays such as ComboBox popups are painted outside their normal
/// parent clip/bounds, so their event routing must escape those bounds too.
pub fn global_overlay_hit_path(widget: &dyn Widget, local_pos: Point) -> Option<Vec<usize>> {
    if !widget.is_visible() {
        return None;
    }
    for (i, child) in widget.children().iter().enumerate().rev() {
        let child_local = child_local_pos(widget, child.bounds(), local_pos);
        if let Some(mut sub_path) = global_overlay_hit_path(child.as_ref(), child_local) {
            sub_path.insert(0, i);
            return Some(sub_path);
        }
    }
    if widget.hit_test_global_overlay(local_pos) {
        Some(vec![])
    } else {
        None
    }
}

/// Centralized event delivery: call the widget's `on_event` and apply the
/// framework's automatic-invalidation policy in ONE place, so no dispatch
/// path can silently forget it.  A [`EventResult::Consumed`] result schedules
/// a repaint via [`crate::animation::request_draw`];
/// [`EventResult::ConsumedQuiet`] and [`EventResult::Ignored`] do not.
///
/// This single hook makes "consume ⇒ repaint" the default, fixing the
/// recurring bug class where a widget mutates paint-affecting state on an
/// event but forgets to request a draw, leaving part of itself stale.
fn deliver(widget: &mut dyn Widget, event: &Event) -> EventResult {
    // `on_event` is never a preview, even inside a dispatch nested in one.
    let _route = super::preview_route::enter_preview(None);
    super::event_observer::notify(widget, event);
    auto_request_draw(widget.on_event(event))
}

/// Apply the auto-invalidation policy to an already-computed [`EventResult`].
/// Shared by [`deliver`] (for `on_event`) and the unconsumed-key path (for
/// `on_unconsumed_key`) so every delivery route honours the same rule.
fn auto_request_draw(result: EventResult) -> EventResult {
    if result.requests_redraw() {
        crate::animation::request_draw();
    }
    result
}

/// Dispatch `event` through a path (list of child indices from the root).
/// Every ancestor of the target first gets
/// [`Widget::preview_event`](crate::widget::Widget::preview_event), root
/// first; then the event bubbles leaf → root through `on_event`. Returns a
/// consuming result if any widget consumed it (preserving the `Consumed` vs
/// `ConsumedQuiet` distinction).
///
/// `pos_in_root` is the event position in the root widget's coordinate space.
/// The function translates it down through each level of the path.
pub fn dispatch_event(
    root: &mut Box<dyn Widget>,
    path: &[usize],
    event: &Event,
    pos_in_root: Point,
) -> EventResult {
    if matches!(event, Event::MouseWheel { .. }) {
        crate::wheel_axes::reset_wheel_axes();
    }
    let result = dispatch_event_dyn(root.as_mut(), path, event, pos_in_root);
    crate::widgets::radio_button::settle_pending_check_at_root(root.as_mut());
    result
}

/// Variant of [`dispatch_event`] that accepts `&mut dyn Widget` as the
/// root. Useful when a parent owns a sub-tree by concrete type (e.g.
/// `Window`'s `title_bar: WindowTitleBar`) and wants to route an event
/// into it via the framework's standard hit-test + bubble dispatch,
/// instead of running coordinate hit-tests inline.
///
/// Every widget on the path can query its root-space placement while it
/// handles the event ([`event_rect_to_root`](super::event_rect_to_root)).
pub fn dispatch_event_dyn(
    root: &mut dyn Widget,
    path: &[usize],
    event: &Event,
    pos_in_root: Point,
) -> EventResult {
    let _root = event_root::enter_dispatch(root);
    dispatch_path(root, path, event, pos_in_root)
}

/// The recursive body of [`dispatch_event_dyn`]: `root`'s local → root
/// transform is already on the event-root stack.
fn dispatch_path(
    root: &mut dyn Widget,
    path: &[usize],
    event: &Event,
    pos_in_root: Point,
) -> EventResult {
    if path.is_empty() {
        let before = crate::animation::invalidation_epoch();
        let result = deliver(root, event);
        if result.requests_redraw() || before != crate::animation::invalidation_epoch() {
            root.mark_dirty();
        }
        return result;
    }
    // Parent-first preview (`Widget::preview_event`): an ancestor sees the
    // event before anything below it. A consuming preview intercepts it.
    // While it runs, `previewed_child` names the child the event goes into.
    let before_preview = crate::animation::invalidation_epoch();
    // A stale index (see below) is never descended into, so the preview is
    // told no child rather than one the event will not enter.
    let next = Some(path[0]).filter(|&idx| idx < root.children().len());
    let preview = {
        let _route = super::preview_route::enter_preview(next);
        auto_request_draw(root.preview_event(event))
    };
    if preview.requests_redraw() || before_preview != crate::animation::invalidation_epoch() {
        root.mark_dirty();
    }
    if preview.is_consumed() {
        return preview;
    }
    let idx = path[0];
    // Path can become stale between when it was captured (hit-test or
    // previous-frame hovered/focus) and when it is dispatched — e.g. a
    // CollapsingHeader collapsed since then and dropped its child.  Rather
    // than panic, just stop descending and deliver the event at this level.
    if idx >= root.children().len() {
        return deliver(root, event);
    }
    let child_bounds = root.children()[idx].bounds();
    let child_pos = child_local_pos(root, child_bounds, pos_in_root);
    let translated_event = translate_event(event, child_pos);

    let before_child = crate::animation::invalidation_epoch();
    let child_result = {
        let _child = event_root::enter_child(root, child_bounds);
        dispatch_path(
            root.children_mut()[idx].as_mut(),
            &path[1..],
            &translated_event,
            child_pos,
        )
    };
    // A radio button the event checked unchecks its siblings here, where
    // its parent is in hand (see `widgets/radio_button.rs`).
    crate::widgets::radio_button::settle_pending_check(root, idx);
    // A child (or descendant) that requested a draw bumped the epoch —
    // invalidate our own cache so the retained backbuffer re-rasters. A
    // quiet consume bumps nothing, so it correctly leaves the cache alone.
    if before_child != crate::animation::invalidation_epoch() {
        root.mark_dirty();
    }
    if child_result.is_consumed() {
        return child_result;
    }
    // Bubble: deliver to this widget too (with original pos_in_root coords),
    // less any wheel axis a descendant took (`crate::wheel_axes`).
    let remaining = crate::wheel_axes::remaining_wheel(event);
    let event = match &remaining {
        None => event,
        Some(None) => return EventResult::Consumed,
        Some(Some(rest)) => rest,
    };
    let before_self = crate::animation::invalidation_epoch();
    let result = deliver(root, event);
    if result.requests_redraw() || before_self != crate::animation::invalidation_epoch() {
        root.mark_dirty();
    }
    result
}

/// Deliver `event` to exactly the widget at `path` — no bubbling — with the
/// usual automatic-invalidation policy, marking every ancestor on the path
/// dirty when the delivery requested a draw. Returns `None` (delivering
/// nothing) when `path` no longer resolves. Used for pointer enter/leave,
/// which each widget on the hovered chain receives in its own right.
pub(crate) fn deliver_exact(
    widget: &mut dyn Widget,
    path: &[usize],
    event: &Event,
) -> Option<EventResult> {
    let _root = event_root::enter_dispatch(widget);
    deliver_exact_path(widget, path, event)
}

/// The recursive body of [`deliver_exact`].
fn deliver_exact_path(
    widget: &mut dyn Widget,
    path: &[usize],
    event: &Event,
) -> Option<EventResult> {
    let before = crate::animation::invalidation_epoch();
    let result = match path.split_first() {
        None => deliver(widget, event),
        Some((&idx, rest)) => {
            let child_bounds = widget.children().get(idx)?.bounds();
            let _child = event_root::enter_child(widget, child_bounds);
            let child = widget.children_mut().get_mut(idx)?;
            deliver_exact_path(child.as_mut(), rest, event)?
        }
    };
    if result.requests_redraw() || before != crate::animation::invalidation_epoch() {
        widget.mark_dirty();
    }
    Some(result)
}

/// Give visible widgets a chance to handle a key ignored by the focused path.
///
/// Traverses in reverse paint order so topmost windows/menu bars win.
pub fn dispatch_unconsumed_key(
    widget: &mut dyn Widget,
    key: &Key,
    modifiers: Modifiers,
) -> EventResult {
    if !widget.is_visible() {
        return EventResult::Ignored;
    }
    let mut consumed = None;
    for child in widget.children_mut().iter_mut().rev() {
        let r = dispatch_unconsumed_key(child.as_mut(), key, modifiers);
        if r.is_consumed() {
            consumed = Some(r);
            break;
        }
    }
    if let Some(r) = consumed {
        widget.mark_dirty();
        return r;
    }
    let before = crate::animation::invalidation_epoch();
    let result = auto_request_draw(widget.on_unconsumed_key(key, modifiers));
    if result.requests_redraw() || before != crate::animation::invalidation_epoch() {
        widget.mark_dirty();
    }
    result
}

/// Produce a version of `event` with mouse positions replaced by `new_pos`.
/// Non-mouse events (key, focus) are returned unchanged.
fn translate_event(event: &Event, new_pos: Point) -> Event {
    match event {
        Event::MouseMove { .. } => Event::MouseMove { pos: new_pos },
        Event::MouseDown {
            button, modifiers, ..
        } => Event::MouseDown {
            pos: new_pos,
            button: *button,
            modifiers: *modifiers,
        },
        Event::MouseUp {
            button, modifiers, ..
        } => Event::MouseUp {
            pos: new_pos,
            button: *button,
            modifiers: *modifiers,
        },
        Event::MouseWheel {
            delta_y,
            delta_x,
            modifiers,
            ..
        } => Event::MouseWheel {
            pos: new_pos,
            delta_y: *delta_y,
            delta_x: *delta_x,
            modifiers: *modifiers,
        },
        Event::FileDropped { paths, .. } => Event::FileDropped {
            pos: new_pos,
            paths: paths.clone(),
        },
        Event::FileDataDropped { files, .. } => Event::FileDataDropped {
            pos: new_pos,
            files: files.clone(),
        },
        Event::FileDragHover { paths, .. } => Event::FileDragHover {
            pos: new_pos,
            paths: paths.clone(),
        },
        // Localize the centroid exactly like a mouse `pos`, but leave the
        // deltas untouched: `translation_delta` (and zoom/rotation) are
        // displacement vectors, invariant under the pure-translation change
        // of coordinate frame that descending the tree performs.
        Event::MultiTouch { info } => {
            let mut info = *info;
            info.center_pos = new_pos;
            Event::MultiTouch { info }
        }
        other => other.clone(),
    }
}

/// Offer `event` to every visible widget in the subtree, depth-first with
/// the same topmost-last-child priority as [`hit_test_subtree`], stopping
/// at the first consumer. Positions are translated into each widget's
/// local space on the way down, exactly like [`dispatch_event`].
///
/// This exists for events that must not be lost when the widget under
/// their position ignores them — file drops foremost: native shells can't
/// always produce an accurate drop position (winit's Windows backend
/// discards the OLE drop point and emits no CursorMoved during the drag),
/// so the position may point at chrome while the only interested handler
/// (a canvas) sits in a sibling subtree the bubble path never reaches.
pub fn dispatch_event_broadcast(
    root: &mut Box<dyn Widget>,
    event: &Event,
    pos_in_root: Point,
) -> EventResult {
    let _root = event_root::enter_dispatch(root.as_ref());
    broadcast_path(root, event, pos_in_root)
}

/// The recursive body of [`dispatch_event_broadcast`].
fn broadcast_path(root: &mut Box<dyn Widget>, event: &Event, pos_in_root: Point) -> EventResult {
    if !root.is_visible() {
        return EventResult::Ignored;
    }
    for i in (0..root.children().len()).rev() {
        let child_bounds = root.children()[i].bounds();
        let child_pos = child_local_pos(root.as_ref(), child_bounds, pos_in_root);
        let translated = translate_event(event, child_pos);
        let r = {
            let _child = event_root::enter_child(root.as_ref(), child_bounds);
            broadcast_path(&mut root.children_mut()[i], &translated, child_pos)
        };
        if r.is_consumed() {
            root.mark_dirty();
            return r;
        }
    }
    let result = deliver(root.as_mut(), event);
    if result.is_consumed() {
        root.mark_dirty();
    }
    result
}

/// Deliver a position-less `event` to every widget in the subtree, visible
/// or not, parents before children, ignoring what each returns.
///
/// For notifications every widget may need regardless of where the pointer
/// is — [`Event::FileDragLeave`] foremost, since the widget showing drag
/// feedback may not be the one under the last reported position.
///
/// Returns whether any widget consumed it; every ancestor of a consumer is
/// marked dirty, as [`dispatch_event`] does along its path, so retained
/// backbuffers repaint the change.
pub(crate) fn deliver_to_all(widget: &mut dyn Widget, event: &Event) -> bool {
    let mut changed = deliver(widget, event).is_consumed();
    for child in widget.children_mut().iter_mut() {
        changed |= deliver_to_all(child.as_mut(), event);
    }
    if changed {
        widget.mark_dirty();
    }
    changed
}

/// Earliest [`Widget::next_draw_deadline`] among `children` — the default
/// walk behind that trait method (the caller has already checked its own
/// visibility; each child applies its own).
pub(crate) fn earliest_child_draw_deadline(
    children: &[Box<dyn Widget>],
) -> Option<web_time::Instant> {
    let mut best: Option<web_time::Instant> = None;
    for c in children {
        if let Some(t) = c.next_draw_deadline() {
            best = Some(match best {
                Some(b) if b <= t => b,
                _ => t,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch_state::{MultiTouchInfo, TouchDeviceId};

    /// `translate_event` must localize a `MultiTouch` centroid exactly like a
    /// mouse `pos`, while leaving the displacement deltas (translation, zoom,
    /// rotation) untouched — they are frame-invariant vectors.
    #[test]
    fn multi_touch_localizes_center_but_not_deltas() {
        let info = MultiTouchInfo {
            device_id: TouchDeviceId(0),
            num_touches: 2,
            zoom_delta: 1.5,
            rotation_delta: 0.3,
            translation_delta: Point::new(10.0, 5.0),
            force: 0.0,
            center_pos: Point::new(100.0, 200.0),
        };
        let local = Point::new(7.0, 9.0);
        let out = translate_event(&Event::MultiTouch { info }, local);
        let Event::MultiTouch { info: out } = out else {
            panic!("translate_event changed the event kind");
        };
        // Centroid follows the localized position.
        assert_eq!(out.center_pos.x, 7.0);
        assert_eq!(out.center_pos.y, 9.0);
        // Displacement vector unchanged — NOT offset by the localization.
        assert_eq!(out.translation_delta.x, 10.0);
        assert_eq!(out.translation_delta.y, 5.0);
        assert_eq!(out.zoom_delta, 1.5);
        assert_eq!(out.rotation_delta, 0.3);
    }
}
