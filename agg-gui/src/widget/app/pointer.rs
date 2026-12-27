//! Pointer-input methods on [`App`] — mouse move/down/up plus the
//! modal-subtree hit extension they share, with the hover (and wheel) a
//! modal lets pass outside its bounds; a move inside a modal clears the
//! hover of the widget it left as the ordinary route does. The hit routes
//! (`routed_hit`, `wheel_hit`) live here too: a wheel, a two-finger gesture
//! or a file drop passes the subtrees that `Widget::passes_scroll_zoom_and_drops`. The press and release entry points keep
//! [`crate::event::mouse_button_held`] current before dispatching. Split out of `app.rs`
//! (800-line guardrail); keyboard routing is in `keyboard.rs`, the wheel
//! entry point stays in `app.rs`.

use super::tree_paths::{path_hidden, widget_at_path_ref};
use crate::event::{Event, Modifiers, MouseButton};
use crate::geometry::Point;
use crate::widget::tree::{
    active_modal_path, dispatch_event, global_overlay_hit_path, hit_test_routed, HitFor,
};
use crate::widget::tree_inspector::set_current_mouse_world;
use crate::widget::{App, Widget};

/// The click-to-focus rule: a pointer press focuses the hit widget when it
/// is focusable and hasn't opted out via
/// [`WidgetBase::focus_on_click`](crate::WidgetBase::focus_on_click).
/// Widgets without a `WidgetBase` always accept click focus.
fn takes_click_focus(w: &dyn Widget) -> bool {
    w.is_focusable() && w.widget_base().map_or(true, |b| b.focus_on_click)
}

impl App {
    /// Apply the click-to-focus rule to a press that landed on `hit`: a
    /// focusable widget takes focus, a widget that
    /// [keeps focus on press](Widget::keeps_focus_on_press) (a menu host)
    /// leaves it alone, and anything else — or no widget — clears it.
    ///
    /// A finger's press on the text field that already has focus raises the
    /// on-screen keyboard when it is down (the mouse focused the field, or
    /// nothing pressed before a focus request), as a tap on a field does
    /// when it takes focus: there is no focus change to raise it.
    fn focus_for_press(&mut self, hit: Option<&[usize]>) {
        self.set_focus_visible(false);
        let widget = hit.and_then(|path| widget_at_path_ref(self.root.as_ref(), path));
        match (hit, widget) {
            (Some(path), Some(w)) if takes_click_focus(w) => {
                let tap_on_focused_field = self.focus.as_deref() == Some(path)
                    && w.accepts_text_input()
                    && crate::touch_emulation::last_press_raises_on_screen_keyboard()
                    && crate::widgets::on_screen_keyboard::is_enabled()
                    && !crate::widgets::on_screen_keyboard::is_raised();
                self.set_focus(Some(path.to_vec()));
                if tap_on_focused_field {
                    super::super::keyboard_scroll::notify_focus_change(
                        Some(path),
                        self.viewport_size.width,
                        self.root.as_mut(),
                        super::super::keyboard_scroll::FocusCause::Moved,
                    );
                }
            }
            (Some(_), Some(w)) if w.keeps_focus_on_press() => {}
            _ => self.set_focus(None),
        }
    }

    /// The widget at `modal_path` and `pos_in_root` in its own coordinates;
    /// `None` when the path no longer names a widget.
    fn modal_local(
        &self,
        modal_path: &[usize],
        pos_in_root: Point,
    ) -> Option<(&dyn Widget, Point)> {
        let mut widget: &dyn Widget = self.root.as_ref();
        let mut pos = pos_in_root;
        for &index in modal_path {
            let child = widget.children().get(index)?;
            let bounds = child.bounds();
            if let Some(t) = widget.child_transform() {
                t.inverse_transform(&mut pos.x, &mut pos.y);
            }
            pos = Point::new(pos.x - bounds.x, pos.y - bounds.y);
            widget = child.as_ref();
        }
        Some((widget, pos))
    }

    /// Extend the active modal widget's path by hit-testing inside its
    /// subtree at `pos_in_root`, so the modal's own children (buttons,
    /// fields, scroll views) receive pointer events. Falls back to the
    /// modal widget itself when nothing inside is hit (the scrim).
    pub(crate) fn extend_modal_path(&self, modal_path: &[usize], pos_in_root: Point) -> Vec<usize> {
        self.extend_modal_path_for(modal_path, pos_in_root, HitFor::Pointer)
    }

    /// [`Self::extend_modal_path`] for the events `hit_for` names.
    fn extend_modal_path_for(
        &self,
        modal_path: &[usize],
        pos_in_root: Point,
        hit_for: HitFor,
    ) -> Vec<usize> {
        let mut full = modal_path.to_vec();
        if let Some((widget, pos)) = self.modal_local(modal_path, pos_in_root) {
            if let Some(sub_path) = hit_test_routed(widget, pos, hit_for) {
                full.extend(sub_path);
            }
        }
        full
    }

    /// Where a pointer move (hover) or a wheel turn at `pos` goes while a
    /// modal is active: the hit inside the modal's subtree. `None` when no
    /// modal is active, or when the modal lets the pointer outside it pass
    /// ([`Widget::modal_hover_passes_outside`]) and `pos` is outside its
    /// bounds; the move or wheel then takes the ordinary hit-tested route,
    /// so the widgets beside a light-dismiss panel still show their cursors
    /// and still scroll and zoom.
    pub(super) fn modal_hover_path(&self, pos: Point) -> Option<Vec<usize>> {
        self.modal_route(pos, HitFor::Pointer)
    }

    /// [`Self::modal_hover_path`] for the events `hit_for` names.
    fn modal_route(&self, pos: Point, hit_for: HitFor) -> Option<Vec<usize>> {
        let modal_path = active_modal_path(self.root.as_ref())?;
        if let Some((widget, local)) = self.modal_local(&modal_path, pos) {
            let bounds = widget.bounds();
            let inside = local.x >= 0.0
                && local.y >= 0.0
                && local.x <= bounds.width
                && local.y <= bounds.height;
            if widget.modal_hover_passes_outside() && !inside {
                return None;
            }
        }
        Some(self.extend_modal_path_for(&modal_path, pos, hit_for))
    }

    /// The widget under `pos` (root space) for the events `hit_for` names:
    /// an app-level overlay first, then the topmost widget that hits, a
    /// [`HitFor::ScrollZoomAndDrops`] event passing the subtrees that
    /// [`Widget::passes_scroll_zoom_and_drops`].
    pub(super) fn routed_hit(&self, pos: Point, hit_for: HitFor) -> Option<Vec<usize>> {
        global_overlay_hit_path(self.root.as_ref(), pos)
            .or_else(|| hit_test_routed(self.root.as_ref(), pos, hit_for))
    }

    /// Where a wheel turn (a trackpad pinch included) at `pos` goes: inside
    /// an active modal as a hover would, else the widget under it, passing
    /// the subtrees that [`Widget::passes_scroll_zoom_and_drops`].
    pub(super) fn wheel_hit(&self, pos: Point) -> Option<Vec<usize>> {
        self.modal_route(pos, HitFor::ScrollZoomAndDrops)
            .or_else(|| self.routed_hit(pos, HitFor::ScrollZoomAndDrops))
    }

    /// Announce the hovered chain for a pointer at `path` inside the active
    /// modal, sending the widget the pointer left the `(-1, -1)` hover-clear
    /// move the ordinary route sends (`App::dispatch_pointer_move`): the move
    /// itself goes only to `path`, so a widget that clears its hover on a
    /// move outside itself (a `Button`) would otherwise keep it.
    fn update_modal_hover(&mut self, path: &[usize]) {
        let to_clear = self.hover_clear_target(Some(path));
        self.update_hover_chain_clearing(Some(path), None, to_clear);
    }

    /// The widget a move to `new` sends the `(-1, -1)` hover-clear: the
    /// previously hovered one, when the move left it. Never while a drag's
    /// capture sits on the same branch as it (the captured widget, one of
    /// its ancestors or one inside it): the clear bubbles and is previewed
    /// along its path, so the drag's owner would take it for a move to
    /// `(-1, -1)`, and it gets every real position anyway.
    pub(super) fn hover_clear_target(&self, new: Option<&[usize]>) -> Option<Vec<usize>> {
        let old = self.hovered.as_deref()?;
        if Some(old) == new {
            return None;
        }
        let on_capture_branch = self
            .captured
            .as_deref()
            .is_some_and(|cap| old.starts_with(cap) || cap.starts_with(old));
        (!on_capture_branch).then(|| old.to_vec())
    }

    /// Mouse cursor moved with an explicit modifier state. Equivalent to
    /// [`App::on_modifiers_changed`] followed by [`App::on_mouse_move`], for
    /// shells whose pointer events carry modifiers (browser `MouseEvent`).
    pub fn on_mouse_move_mods(&mut self, screen_x: f64, screen_y: f64, mods: Modifiers) {
        self.on_modifiers_changed(mods);
        self.on_mouse_move(screen_x, screen_y);
    }

    /// Mouse cursor moved. `screen_y` is Y-down physical pixels.
    /// `Event::MouseMove` carries no modifiers; widgets read
    /// [`crate::event::current_modifiers`] while handling it.
    pub fn on_mouse_move(&mut self, screen_x: f64, screen_y: f64) {
        self.deliver_mouse_move(screen_x, screen_y);
        // A drag in the focused field moves its selection: keep it for a
        // rebuilt field (`focus_change.rs`). A hover changes no selection.
        if self.captured.is_some() {
            self.remember_told_selection();
        }
    }

    fn deliver_mouse_move(&mut self, screen_x: f64, screen_y: f64) {
        crate::animation::note_user_input();
        // Reset cursor so the hovered widget can set it; Default if nothing sets it.
        self.resolve_tracked_paths();
        crate::cursor::reset_cursor_icon();
        let screen = self.flip_y(screen_x, screen_y);
        if crate::widgets::on_screen_keyboard::handle_software_keyboard_mouse_move(screen) {
            self.drain_keyboard_synthetic_keys();
            return;
        }
        let pos = super::keyboard_scroll::lift_to_world(screen);
        set_current_mouse_world(pos);
        if let Some(path) = self.modal_hover_path(pos) {
            self.update_modal_hover(&path);
            let event = Event::MouseMove { pos };
            // A widget holding the capture (a slider thumb, a resize edge)
            // gets every move until the release, wherever the pointer is,
            // as on the non-modal path (`dispatch_mouse_move`); the hit
            // path only decides hover.
            let target = self.captured.clone().unwrap_or_else(|| path.clone());
            dispatch_event(&mut self.root, &target, &event, pos);
            self.store_hovered(Some(path));
            self.note_tooltip_hover();
            return;
        }
        self.dispatch_mouse_move(pos);
    }

    /// Mouse button pressed. `screen_y` is Y-down physical pixels. The
    /// press reports a click count of 1 that is not stated
    /// ([`crate::event::current_click_count`]); a shell that counts clicks
    /// goes through [`InputForwarder`](crate::shell_input::InputForwarder),
    /// and a caller that knows the count uses
    /// [`on_mouse_down_clicks`](Self::on_mouse_down_clicks).
    pub fn on_mouse_down(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: MouseButton,
        mods: Modifiers,
    ) {
        self.on_mouse_down_counted(screen_x, screen_y, button, mods, 1, false);
    }

    /// Mouse button pressed with a stated click count (C#'s
    /// `MouseEventArgs.Clicks`): 2 for the second press of a double click,
    /// 1 for a single click. Widgets read it while handling the press
    /// ([`crate::event::current_click_count`],
    /// [`crate::event::is_double_click`]), and a stated count overrides the
    /// text editors' own multi-click timing. `screen_y` is Y-down physical
    /// pixels.
    pub fn on_mouse_down_clicks(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: MouseButton,
        mods: Modifiers,
        clicks: u32,
    ) {
        self.on_mouse_down_counted(screen_x, screen_y, button, mods, clicks, true);
    }

    /// A press whose click count is `clicks`; `stated` when its sender said
    /// so rather than the forwarder working it out (see
    /// `event::click_count`).
    pub(crate) fn on_mouse_down_counted(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: MouseButton,
        mods: Modifiers,
        clicks: u32,
        stated: bool,
    ) {
        self.end_focusing_press();
        self.deliver_press(screen_x, screen_y, button, mods, clicks, stated);
        // The press may have placed the focused field's caret: keep it for a
        // rebuilt field (`focus_change.rs`).
        self.remember_told_selection();
    }

    fn deliver_press(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: MouseButton,
        mods: Modifiers,
        clicks: u32,
        stated: bool,
    ) {
        crate::animation::note_user_input();
        crate::event::begin_press(clicks, stated);
        // Held from here, whoever (if anyone) handles the press.
        crate::event::note_button_down(button);
        self.take_ownerless(button);
        self.on_modifiers_changed(mods);
        self.resolve_tracked_paths();
        let screen = self.flip_y(screen_x, screen_y);
        // On-screen keyboard captures pointer events on its panel area
        // before anything in the tree gets a look. Returning here also
        // means the focused widget keeps focus (so the keyboard does
        // not dismiss itself by stealing focus on every key tap).
        if crate::widgets::on_screen_keyboard::handle_software_keyboard_mouse_down(
            screen, button, mods,
        ) {
            return;
        }
        // Noted only for presses the tree gets: a click on a key leaves the
        // latest press a finger's, so a focus its Enter moves keeps the
        // keyboard up.
        crate::touch_emulation::long_press::note_press();
        let pos = super::keyboard_scroll::lift_to_world(screen);
        set_current_mouse_world(pos);
        // A press hides any visible central tooltip and keeps it suppressed
        // until the pointer leaves and re-enters a tipped widget.
        crate::widgets::tooltip::controller::on_pointer_down();
        // Count this press so widgets running their own multi-click gesture
        // (Scene's background double-click) can detect an intervening press
        // even when a hosted child consumes it before it can bubble.
        crate::animation::bump_pointer_press_epoch();
        let modal_path = active_modal_path(self.root.as_ref());
        let event = Event::MouseDown {
            pos,
            button,
            modifiers: mods,
        };
        if let Some(path) = modal_path {
            // Hit-test inside the modal subtree so its children get the
            // click, with the same click-to-focus rule as the normal path
            // (text fields in dialogs need focus to type).
            let path = self.extend_modal_path(&path, pos);
            self.update_hover_chain(Some(&path), None);
            self.focus_for_press(Some(&path));
            crate::widgets::on_screen_keyboard::take_modal_text_entry_press();
            if dispatch_event(&mut self.root, &path, &event, pos).is_consumed() {
                self.store_captured(Some(path));
            }
            if crate::widgets::on_screen_keyboard::take_modal_text_entry_press() {
                self.raise_keyboard_for_modal_entry_tap();
            }
            return;
        }
        let hit = self.compute_hit(pos);
        // The press announces where it landed (agg-sharp's `OnMouseDown`
        // updates `UnderMouseState`), so a press with no move before it
        // still enters and leaves the widgets it lands on and leaves.
        self.update_hover_chain(hit.as_deref(), Some(pos));

        // Click-to-focus: a focusable hit widget (one that accepts focus
        // from a click) takes focus; a menu host leaves it where it is.
        self.focus_for_press(hit.as_deref());

        if let Some(mut path) = hit {
            let result = dispatch_event(&mut self.root, &path, &event, pos);
            if result.is_consumed() {
                self.maybe_bring_to_front(&mut path);
                // One that hid itself by the press keeps it, or the release
                // would click what is under it.
                let capture_path = match path_hidden(self.root.as_ref(), &path) {
                    true => path,
                    false => self.compute_hit(pos).unwrap_or(path),
                };
                self.store_captured(Some(capture_path));
            }
        }
        // NO blanket request_draw.  Mouse-down on an inert area must not
        // cause a repaint.  Each widget that changes visual state in
        // response to a MouseDown (button press, window raise, focus
        // indicator on the focus-gained widget, etc.) is responsible for
        // calling `crate::animation::request_draw` itself.
    }

    /// Mouse button released. `screen_y` is Y-down. The release reports a
    /// click count of 1 while the press it ends is remembered for
    /// [`crate::event::is_double_click`] until it has been dispatched.
    pub fn on_mouse_up(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        button: MouseButton,
        mods: Modifiers,
    ) {
        crate::animation::note_user_input();
        crate::event::begin_release();
        self.release(screen_x, screen_y, button, mods);
        crate::event::end_release();
        // A focusing click selects a field's text as the button comes up.
        self.remember_told_selection();
        self.end_focusing_press();
    }

    fn release(&mut self, screen_x: f64, screen_y: f64, button: MouseButton, mods: Modifiers) {
        // Up before anything hears the release, wherever it is delivered.
        crate::event::note_button_up(button);
        self.on_modifiers_changed(mods);
        self.resolve_tracked_paths();
        let screen = self.flip_y(screen_x, screen_y);
        // On-screen keyboard owns release events on its panel; releases
        // here commit a key tap and synthesize a `KeyDown`. After
        // consumption we drain the synthetic-key queue so the focused
        // text widget receives the character in the same frame.
        if crate::widgets::on_screen_keyboard::handle_software_keyboard_mouse_up(
            screen, button, mods,
        ) {
            self.captured = None;
            self.drain_keyboard_synthetic_keys();
            return;
        }
        let pos = super::keyboard_scroll::lift_to_world(screen);
        set_current_mouse_world(pos);
        crate::widgets::tooltip::controller::on_pointer_up();
        if self.take_ownerless(button) {
            // Its widget was hidden: the press is over (`hidden.rs`).
            if self.captured.is_none() {
                self.refresh_hover_after_release(pos);
            }
            return;
        }
        let event = Event::MouseUp {
            pos,
            button,
            modifiers: mods,
        };
        if let Some(path) = active_modal_path(self.root.as_ref()) {
            // Deliver the release where the press was captured (button
            // click completion), falling back to the hit inside the modal.
            let path = self
                .captured
                .take()
                .unwrap_or_else(|| self.extend_modal_path(&path, pos));
            dispatch_event(&mut self.root, &path, &event, pos);
            self.refresh_hover_after_release(pos);
            return;
        }
        // Deliver release to captured widget first (if any), then clear capture.
        let released = self.captured.take();
        if let Some(path) = &released {
            dispatch_event(&mut self.root, path, &event, pos);
        } else {
            let hit = self.compute_hit(pos);
            if let Some(path) = hit {
                dispatch_event(&mut self.root, &path, &event, pos);
            }
        }
        // A release over the widget that held the capture leaves it where it
        // is: it is still the hovered widget, it just handled the pointer at
        // this very spot, and its cursor stands. agg-sharp sends no move on a
        // release, so it gets none here either; only the hovered set catches
        // up with what capture held still.
        if released.is_some() && self.compute_hit(pos) == released {
            self.update_hover_chain(released.as_deref(), Some(pos));
            self.store_hovered(released);
            return;
        }
        // The widget that held the capture saw every move with its real
        // position and now the release, so it already knows where the
        // pointer is: it gets no off-widget hover-clearing move (which
        // agg-sharp, sending no move on a release, would not send either).
        // One hidden meanwhile is not where it was: the clear is how it learns
        // that the pointer over its old place is not over it. One removed
        // gets none: its parent would hear it instead.
        if self.hovered == released {
            let hidden = |path: &[usize]| path_hidden(self.root.as_ref(), path);
            if !released.as_deref().is_some_and(hidden) {
                self.store_hovered(None);
            }
        }
        self.refresh_hover_after_release(pos);
    }

    /// Re-resolve the cursor at the last pointer position when a widget
    /// asked for it with [`crate::invalidate_cursor`] since the last call.
    ///
    /// The move goes where a real one would (the captured widget, else the
    /// widget under the pointer), so a widget the mouse is not over cannot
    /// claim the cursor, and a captured one can wherever the pointer is.
    /// [`App::paint`] runs this first; a test or shell may call it directly.
    /// Nothing is re-dispatched while the pointer is outside the window.
    pub fn refresh_cursor(&mut self) {
        if !crate::cursor::take_cursor_invalidation() {
            return;
        }
        if self.captured.is_none() && self.hovered.is_none() {
            return;
        }
        let Some(pos) = crate::widget::tree_inspector::current_mouse_world() else {
            return;
        };
        self.resolve_tracked_paths();
        if let Some(cap_path) = self.captured.clone() {
            // A drag's cursor belongs to its captured widget, which gets
            // the move wherever the pointer is (as `on_mouse_move` does).
            crate::cursor::reset_cursor_icon();
            dispatch_event(&mut self.root, &cap_path, &Event::MouseMove { pos }, pos);
        } else {
            self.refresh_hover_after_release(pos);
        }
    }

    /// Re-resolve hover (and with it the cursor icon) at the release
    /// point. Capture has just ended, so the widget that owned the drag
    /// (a splitter bar, a text selection) no longer gets every move; a
    /// release away from it would otherwise leave its drag cursor
    /// latched until the next real mouse move. Mirrors `on_mouse_move`:
    /// reset to `Default`, then let the widget now under the pointer
    /// claim the cursor. The shells re-apply `current_cursor_icon()`
    /// after every press and release.
    fn refresh_hover_after_release(&mut self, pos: Point) {
        crate::cursor::reset_cursor_icon();
        if let Some(path) = self.modal_hover_path(pos) {
            self.update_modal_hover(&path);
            dispatch_event(&mut self.root, &path, &Event::MouseMove { pos }, pos);
            self.store_hovered(Some(path));
            return;
        }
        self.dispatch_mouse_move(pos);
    }
}
