use super::*;

mod access;
mod activation;
mod file_drop;
mod focus_change;
mod gesture;
mod hidden;
mod hover_chain;
mod ime;
mod keyboard;
mod keyboard_caret;
mod path_anchor;
mod pinch;
pub use path_anchor::WidgetAnchor;
mod pointer;
mod tooltip_target;
mod touch;
mod tree_paths;
mod under_mouse;
mod voice;
mod widget_id;
pub(crate) use access::{deliver_action_from, first_focusable_below};
use tree_paths::{collect_focusable, widget_at_path, widget_at_path_ref};
pub use under_mouse::{under_mouse_state_of, UnderMouseState};
pub(crate) use widget_id::Anchored;
pub use widget_id::WidgetId;

// ---------------------------------------------------------------------------
// App — top-level owner of the widget tree
// ---------------------------------------------------------------------------

/// Owns the widget tree, handles focus, and converts OS events to Y-up coords.
///
/// Create with [`App::new`], call [`App::layout`] every frame before
/// [`App::paint`], and feed OS events through the `on_*` methods. Each of
/// those that carries the user's input records its time for
/// [`crate::animation::last_input_at`].
pub struct App {
    root: Box<dyn Widget>,
    /// Current focus path (indices from root into children vec).
    /// `None` means no widget has focus.
    focus: Option<Vec<usize>>,
    /// Path to the widget last seen under the cursor (for hover clearing).
    hovered: Option<Vec<usize>>,
    /// Hovered chain last announced with `MouseEnter`/`MouseLeave`; equals
    /// `hovered` except while pointer capture holds. See [`hover_chain`].
    hover_chain: Option<Vec<usize>>,
    /// Whether the deepest widget of `hover_chain` is first under the mouse
    /// (see `under_mouse.rs`).
    hover_first: bool,
    /// Widgets under the pointer that are not on `hover_chain` (covered).
    hover_covered: hover_chain::HoverCovered,
    /// Mouse-captured widget path. Set when a widget consumes `MouseDown`;
    /// cleared on `MouseUp`, or as that widget is hidden. While set,
    /// `MouseMove` events go to the captured widget regardless of cursor
    /// position — enabling slider drag-outside-bounds.
    captured: Option<Vec<usize>>,
    /// Buttons still held whose press ended as its widget was hidden; their
    /// releases go to nobody. See [`hidden`].
    ownerless_buttons: Vec<crate::event::MouseButton>,
    /// Gesture-captured widget path. Set on the frame a multi-touch gesture
    /// begins if the widget under the initial centroid consumes
    /// `Event::MultiTouch`; the whole gesture then routes there (capture
    /// semantics) even as the centroid drifts. Cleared when the aggregate
    /// returns to `None`. See [`super::app::gesture`].
    gesture_captured: Option<Vec<usize>>,
    /// Widget identities along the four paths above, so they follow their
    /// widgets when a parent reorders its children. See [`path_anchor`].
    anchors: path_anchor::TrackedAnchors,
    /// The widget last sent `FocusGained`: the stamp written into its
    /// `WidgetBase` and its text selection as last seen, carried to a
    /// replacement. See [`focus_change`].
    told: focus_change::ToldFocus,
    /// How the focus came: by keyboard (shown) or by a press (not). See
    /// [`focus_change`].
    focus_visible: bool,
    /// Whether last frame's aggregate was `Some` — lets the gesture router
    /// detect the `None`→`Some` start edge (when it hit-tests) versus an
    /// ongoing gesture (when it delivers to the captured path only).
    gesture_in_progress: bool,
    /// A file drag is over the window: a `FileDragHover` was delivered and
    /// no `FileDragLeave` has ended it yet. See [`file_drop`].
    file_drag_active: bool,
    /// The platform's last composition text was not empty: an input-method
    /// composition is showing, so the empty preedit that ends it is the
    /// user's input. See [`ime`].
    platform_preedit_showing: bool,
    /// Viewport height in pixels — used for Y-down → Y-up conversion.
    viewport_height: f64,
    /// Viewport size in logical pixels from the most recent layout pass.
    viewport_size: Size,
    /// Optional legacy key handler called after widget-tree dispatch.
    /// Returns `true` if the key was handled.
    global_key_handler: Option<Box<dyn FnMut(Key, Modifiers) -> bool>>,
    /// Multi-touch gesture recogniser.  Platform shells feed raw touches
    /// through [`App::on_touch_start/move/end/cancel`]; widgets read the
    /// per-frame aggregate via [`crate::current_multi_touch`].
    touch_state: crate::touch_state::TouchState,
    /// Primary-finger mouse emulation (tap = left click, drag =
    /// middle-drag pan).  Fed by the same `on_touch_*` entry points;
    /// its commands are replayed through `on_mouse_*` so shells only
    /// ever forward raw touches.  See [`crate::touch_emulation`].
    touch_mouse_emu: crate::touch_emulation::TouchMouseEmu,
    /// The finger typing on the on-screen keyboard and where it last was
    /// (logical, Y-up); it bypasses the mouse emulation (`app/touch.rs`).
    keyboard_touch: Option<(
        crate::touch_state::TouchDeviceId,
        crate::touch_state::TouchId,
        Point,
    )>,
    /// A trackpad's pinch and rotate as two virtual fingers, fed into
    /// `touch_state` on their own device. See `app/pinch.rs`.
    trackpad_fingers: crate::trackpad_pinch_fingers::TrackpadPinchFingers,
    /// Last `async_state_epoch` `App::paint` observed.  When a paint finds
    /// it moved, it marks dirty every widget whose `depends_on_async_state`
    /// says the change can stale its retained pixels
    /// (`tree::mark_async_state_dependents_dirty`), so a freshly-loaded
    /// image (or any async result that landed outside event dispatch)
    /// lands in newly-rasterised retained backbuffers, not stale FBO
    /// contents, while caches only their own setters invalidate stay.
    last_async_state_epoch: u64,
    /// `async_state_epoch` snapshot taken at the start of the most recent
    /// [`App::layout`] (`None` until the first layout).  When
    /// [`App::paint`] observes a newer epoch, the async change landed after
    /// this frame's layout, so paint requests one follow-up frame to
    /// re-lay-out against it.
    layout_async_state_epoch: Option<u64>,
}

impl App {
    /// Create a new `App` with `root` as the root widget.
    pub fn new(root: Box<dyn Widget>) -> Self {
        Self {
            root,
            focus: None,
            hovered: None,
            hover_chain: None,
            hover_first: false,
            hover_covered: Default::default(),
            captured: None,
            ownerless_buttons: Vec::new(),
            gesture_captured: None,
            anchors: path_anchor::TrackedAnchors::default(),
            told: focus_change::ToldFocus::default(),
            focus_visible: true,
            gesture_in_progress: false,
            file_drag_active: false,
            platform_preedit_showing: false,
            viewport_height: 1.0,
            viewport_size: Size::new(1.0, 1.0),
            global_key_handler: None,
            touch_state: crate::touch_state::TouchState::new(),
            touch_mouse_emu: crate::touch_emulation::TouchMouseEmu::new(),
            keyboard_touch: None,
            trackpad_fingers: crate::trackpad_pinch_fingers::TrackpadPinchFingers::new(
                crate::trackpad_pinch_fingers::TRACKPAD_FINGER_RADIUS,
            ),
            last_async_state_epoch: 0,
            layout_async_state_epoch: None,
        }
    }

    /// Access the root widget — used by tests and inspectors that need to
    /// introspect the laid-out tree without re-routing events through the
    /// full dispatch machinery.  Pair with [`find_widget_by_id`] to locate
    /// a specific widget by its `Widget::id()` (e.g. a Window's title).
    pub fn root(&self) -> &dyn Widget {
        self.root.as_ref()
    }

    /// Mutable counterpart to [`root`].  Required when a test wants to
    /// drive a specific sub-widget directly (e.g. reading ScrollView
    /// scroll offset) after the App has routed an event.
    pub fn root_mut(&mut self) -> &mut dyn Widget {
        self.root.as_mut()
    }

    /// Return the type name of the currently focused widget, if any.
    pub fn focused_widget_type_name(&self) -> Option<&'static str> {
        self.focus
            .as_deref()
            .and_then(|path| widget_at_path_ref(self.root.as_ref(), path))
            .map(|w| w.type_name())
    }

    /// Whether the focused widget accepts typed text (a `TextField`, `TextArea`,
    /// `RichTextEdit`, or a `DragValue` in its edit mode).
    ///
    /// Web shells use this to decide when to focus the hidden DOM `<textarea>`
    /// that backs IME composition *and* clipboard events: without it focused,
    /// the browser never delivers `copy` / `cut` / `paste` events to a
    /// canvas-only app, so the in-canvas editors get no clipboard bridge.
    ///
    /// Delegates straight to [`Widget::accepts_text_input`] on the focused
    /// widget rather than matching type-name strings, so any new editor that
    /// overrides the trait is enrolled automatically (a hardcoded name list
    /// would silently miss it and reintroduce exactly the wasm clipboard bug).
    pub fn focused_is_text_input(&self) -> bool {
        self.focus
            .as_deref()
            .and_then(|path| widget_at_path_ref(self.root.as_ref(), path))
            .is_some_and(|w| w.accepts_text_input())
    }

    /// Register a legacy global key handler invoked only after the widget tree
    /// has ignored the key. Prefer widget-owned key handling for new behavior.
    ///
    /// Return `true` for a key the handler acted on. That answer matters for
    /// Ctrl+Tab / Ctrl+Shift+Tab (and the Meta variants): they are offered
    /// here *before* focus traversal and never to widgets, and a `true`
    /// stops the traversal. A handler that records every key should answer
    /// `false` for Tab chords it does not use, or keyboard focus can no
    /// longer leave a widget that consumes plain Tab. While a modal is
    /// showing the chord is not offered and focus traverses; that includes a
    /// `with_key_passthrough` sheet, a known limitation.
    ///
    /// # Example
    /// ```ignore
    /// app.set_global_key_handler(|key, mods| {
    ///     if mods.ctrl && mods.shift && key == Key::O {
    ///         organize_windows();
    ///         return true;
    ///     }
    ///     false
    /// });
    /// ```
    pub fn set_global_key_handler(
        &mut self,
        handler: impl FnMut(Key, Modifiers) -> bool + 'static,
    ) {
        self.global_key_handler = Some(Box::new(handler));
    }

    /// Lay out the widget tree to fill `viewport`.  `viewport` is in **physical
    /// pixels** (e.g. `window.inner_size()` on native, `canvas.width/height` on
    /// wasm); this method divides by the current device scale factor so the
    /// widget tree lays out in logical (device-independent) units.  Call once
    /// per frame before [`paint`][Self::paint].
    pub fn layout(&mut self, viewport: Size) {
        self.tick_long_press();
        // A held Backspace repeats while the finger rests: the edit is laid
        // out this frame.
        self.deliver_held_key_repeats();
        self.deliver_system_paste();
        // Snapshot BEFORE laying out: a signal arriving mid-layout is then
        // treated as post-layout and earns a follow-up frame (see `paint`).
        self.layout_async_state_epoch = Some(crate::animation::async_state_epoch());
        // Consume a pending `request_layout` before the pass for the same
        // reason: a widget re-requesting during this layout keeps its request
        // pending, so the host lays out again next frame.
        crate::animation::take_layout_request();
        // Effective scale combines hardware DPR with the UX zoom
        // factor — mobile platforms set ux_scale ≈ 1.7 so widgets at
        // their natural logical size read comfortably at arm's length.
        let scale = crate::ux_scale::effective_scale().max(1e-6);
        let logical = Size::new(viewport.width / scale, viewport.height / scale);
        self.viewport_height = logical.height;
        self.viewport_size = logical;
        set_current_viewport(logical);
        // Fresh safe-area for this frame. The on-screen keyboard is the
        // one library-owned edge obstruction, so it reserves its strip
        // here; app chrome (rails, trays) reserves via
        // `widgets::ReserveInset` during the tree layout below.
        crate::overlay_insets::begin_frame();
        if crate::widgets::on_screen_keyboard::is_visible() {
            crate::overlay_insets::reserve(crate::layout_props::Insets {
                bottom: crate::widgets::on_screen_keyboard::target_panel_height(logical.width),
                ..crate::layout_props::Insets::default()
            });
        }
        // With the keyboard-resized layout on, the root takes the room above
        // the keyboard (`widget/keyboard_resize.rs`); otherwise all of it.
        let room = crate::widgets::on_screen_keyboard::layout_room(logical);
        let root_size = Size::new(logical.width, logical.height - room);
        self.root
            .set_bounds(Rect::new(0.0, 0.0, root_size.width, root_size.height));
        let app = WidgetId::of(self.root.as_ref());
        crate::touch_emulation::fling::laying_out(app, || self.root.layout(root_size));
        // Layout is where containers adopt queued reorders; follow them.
        self.resolve_tracked_paths();
        self.apply_pending_focus();
        self.drop_unreachable_focus();
        self.end_hidden_pointer();
        self.sync_modal_text_entry();
        // Re-evaluate the keyboard-avoidance lift against FRESH bounds
        // (see `keyboard_scroll::relift_after_layout` for the why).
        crate::widget::keyboard_scroll::relift_after_layout(
            self.focus.as_deref(),
            logical.width,
            self.root.as_mut(),
        );
    }

    /// Service a pending programmatic focus request
    /// ([`crate::focus::request_focus`]). Runs at the end of [`layout`] so the
    /// tree (and thus the set of focusable widgets) reflects any visibility
    /// change made in the same handler that requested focus. Moves focus to
    /// the focusable widget whose [`Widget::focus_id`] matches; no-op when
    /// there's no request or no match.
    ///
    /// A pending blur ([`crate::focus::request_blur`] /
    /// [`crate::focus::release_focus`]) is applied first, as `set_focus(None)`
    /// so the widget that had focus receives `FocusLost`; a traversal request
    /// ([`crate::focus::request_focus_traversal`]) last.
    fn apply_pending_focus(&mut self) {
        if let Some(blur) = crate::focus::take_blur_request() {
            let applies = match blur {
                crate::focus::BlurRequest::Any => true,
                crate::focus::BlurRequest::Owner(id) => self.focus.as_ref().is_some_and(|p| {
                    widget_at_path_ref(self.root.as_ref(), p)
                        .is_some_and(|w| w.focus_id() == Some(id))
                }),
            };
            if applies {
                self.set_focus(None);
            }
        }
        if let Some(id) = crate::focus::take_focus_request() {
            let mut all: Vec<Vec<usize>> = Vec::new();
            collect_focusable(self.root.as_ref(), &mut Vec::new(), &mut all);
            let target = all.into_iter().find(|p| {
                widget_at_path_ref(self.root.as_ref(), p).is_some_and(|w| w.focus_id() == Some(id))
            });
            if let Some(path) = target {
                self.set_focus(Some(path));
            }
        }
        if let Some(forward) = crate::focus::take_focus_traversal_request() {
            self.advance_focus(forward);
        }
    }

    /// Paint the entire widget tree into `ctx`. Call after [`layout`][Self::layout].
    ///
    /// Applies a `ctx.scale(dps, dps)` transform up-front so the whole tree —
    /// widget dimensions, font sizes, margins — is rendered at physical pixel
    /// density on HiDPI screens without any widget having to know about DPI.
    ///
    /// Also clears the immediate draw flag so widgets can re-request it during
    /// this paint if they need another frame; hosts read [`wants_draw`]
    /// after `paint` returns to decide whether to schedule continuous draws.
    ///
    /// A draw scheduled earlier in the same frame survives this clear when the
    /// host marked the frame's start ([`crate::animation::begin_frame`]).
    pub fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        crate::animation::clear_for_paint();
        // A cursor changed by code since the last frame (see
        // `crate::invalidate_cursor`); shells apply the cursor after paint.
        self.refresh_cursor();
        // Async-state walk: an image load (or other async source) that
        // finished outside event dispatch, or queued idle work, advanced
        // `async_state_epoch`.  Mark dirty every widget whose
        // `depends_on_async_state` says that can stale its retained
        // pixels, so freshly-decoded pixels never land inside a Window FBO
        // whose cache check sees no other change and composites the
        // previous frame's bitmap.  A widget that opts out (a `Label`,
        // whose setters and layout invalidate it) keeps its cache, and the
        // backbuffer paths skip the epoch for it (`paint/offscreen.rs`).
        // One deterministic hook at the start of paint.
        let async_epoch = crate::animation::async_state_epoch();
        if async_epoch != self.last_async_state_epoch {
            tree::mark_async_state_dependents_dirty(self.root.as_mut());
            self.last_async_state_epoch = async_epoch;
        }
        // The dirty walk fixes pixels, not layout.  If the async change
        // landed after this frame's layout (worker signal between the host's
        // layout and this paint), ask for one more frame so the next layout
        // sees it.  Advancing the snapshot makes this once-per-signal even
        // for a host that repaints without re-laying-out — no redraw loop.
        if let Some(laid_out) = self.layout_async_state_epoch {
            if laid_out != async_epoch {
                self.layout_async_state_epoch = Some(async_epoch);
                crate::animation::request_draw_tagged("app.async_after_layout");
            }
        }
        let viewport = self.viewport_size;
        crate::widgets::combo_box::begin_combo_popup_frame(viewport);
        crate::widgets::tooltip::begin_tooltip_frame(viewport);
        // Central tooltip pass: record the deepest hovered widget carrying a
        // `with_tooltip` string. Popup-menu rows offer their tips while the
        // tree paints, and `paint_lifted_tree` resolves the frame after the
        // global-overlay pass, so the tip paints above all clips and menus.
        self.begin_tooltip_controller_frame();
        // Recompute the multi-touch aggregate once per paint and publish
        // to the thread-local — widgets read it during `on_event` or
        // `paint` without an explicit `&App` reference.
        self.touch_state.update_gesture();
        crate::touch_state::set_current(self.touch_state.current());
        // Route the aggregate as a captured `Event::MultiTouch` before the
        // paint traversal runs: a consuming widget marks its cached window
        // subtree dirty (via the normal Consumed → request_draw → epoch-bump
        // → mark_dirty chain), so the fold it applied here re-rasters this
        // same frame.  See `super::app::gesture`.
        self.dispatch_gesture();
        // Dictated text reaches the focused field before it paints.
        self.pump_voice_input();
        // Tick the keyboard-driven lift once per paint.  Translates
        // the widget tree (and its global overlays) upward by `lift`
        // pixels so a focused field doesn't disappear behind the
        // soft-keyboard panel; the panel itself paints unlifted so
        // it always sits at the bottom of the viewport.
        let lift = super::keyboard_scroll::tick_lift();
        // Use the combined device-DPR × UX-zoom scale so widgets at
        // their natural logical size render at the right physical pixel
        // count *and* at a comfortable on-screen footprint.
        let scale = crate::ux_scale::effective_scale();
        if (scale - 1.0).abs() > 1e-6 {
            ctx.save();
            ctx.scale(scale, scale);
            super::keyboard_scroll::paint_lifted_tree(self.root.as_mut(), ctx, viewport, lift);
            crate::widgets::on_screen_keyboard::paint_software_keyboard(ctx, viewport);
            self.paint_long_press_cue(ctx);
            ctx.restore();
        } else {
            super::keyboard_scroll::paint_lifted_tree(self.root.as_mut(), ctx, viewport, lift);
            crate::widgets::on_screen_keyboard::paint_software_keyboard(ctx, viewport);
            self.paint_long_press_cue(ctx);
        }
    }

    /// After a paint pass, returns `true` if any widget requested another frame
    /// (e.g. an in-progress hover animation).  Hosts should use this to set
    /// their event-loop control flow to continuous polling while it's `true`.
    ///
    /// Combines the visibility-gated tree-walk signal ([`Widget::needs_draw`])
    /// with the immediate draw request flag ([`crate::animation::wants_draw`],
    /// which also stays `true` while a [`crate::animation::request_layout`] is
    /// pending).
    /// Widgets call `request_draw` for ordinary visual invalidation; scheduled
    /// draw needs such as cursor blink should use `needs_draw` /
    /// `next_draw_deadline` so hidden subtrees do not keep the loop awake.
    pub fn wants_draw(&self) -> bool {
        self.root.needs_draw()
            || crate::animation::wants_draw()
            || crate::widgets::on_screen_keyboard::needs_draw()
            || super::keyboard_scroll::is_lift_animating()
    }

    /// Earliest scheduled draw deadline across the visible widget tree.
    /// Hosts translate `Some(t)` into `ControlFlow::WaitUntil(t)` so that
    /// e.g. a text field's cursor blink wakes the loop exactly at the flip
    /// boundary.  Invisible subtrees contribute nothing.
    pub fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        // Two schedule channels feed the host's WaitUntil: per-widget
        // deadlines (cursor blink) from the tree walk, and the global
        // `animation::request_draw_after` thread-local. Both are read
        // non-destructively so a host can re-arm `WaitUntil` idempotently
        // every idle iteration — an intervening non-repainting event can no
        // longer strand the scheduled wake. A due global deadline surfaces
        // separately through `animation::wants_draw`. Serve the earliest.
        let widget = self.root.next_draw_deadline();
        let scheduled = crate::animation::peek_next_draw_deadline();
        match (widget, scheduled) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (deadline, None) | (None, deadline) => deadline,
        }
    }

    // --- Platform event ingestion ---
    //
    // Hosts pass raw physical-pixel coordinates (e.g. `e.clientX * devicePixelRatio`
    // in wasm, or `WindowEvent::CursorMoved.position` on native).  These methods
    // divide by the current device scale factor and flip Y so widget code sees
    // logical Y-up coordinates matching the layout pass.

    /// Mouse wheel scrolled. `screen_y` is Y-down. Convention matches
    /// `winit` / `WheelEvent`: positive `delta_y` = wheel rotated
    /// forward = user wants to see content ABOVE the current view.
    /// Scroll containers DECREASE their offset when `delta_y` is
    /// positive. Positive `delta_x` = see content to the LEFT.
    pub fn on_mouse_wheel(&mut self, screen_x: f64, screen_y: f64, delta_y: f64) {
        self.on_mouse_wheel_xy_mods(screen_x, screen_y, 0.0, delta_y, Modifiers::default());
    }

    /// Mouse wheel with an explicit horizontal component (trackpad pan,
    /// shift+wheel via the platform harness).
    pub fn on_mouse_wheel_xy(&mut self, screen_x: f64, screen_y: f64, delta_x: f64, delta_y: f64) {
        self.on_mouse_wheel_xy_mods(screen_x, screen_y, delta_x, delta_y, Modifiers::default());
    }

    /// Mouse wheel with explicit horizontal component and modifier state.
    ///
    /// While a modal is active the wheel goes into the modal's subtree,
    /// except outside a modal that lets the pointer pass
    /// ([`Widget::modal_hover_passes_outside`]): there it reaches the widget
    /// under the pointer, as a move's hover does (`modal_hover_path`). It
    /// passes widgets that [`Widget::passes_scroll_zoom_and_drops`].
    pub fn on_mouse_wheel_xy_mods(
        &mut self,
        screen_x: f64,
        screen_y: f64,
        delta_x: f64,
        delta_y: f64,
        modifiers: Modifiers,
    ) {
        crate::animation::note_user_input();
        self.resolve_tracked_paths();
        let pos = super::keyboard_scroll::lift_to_world(self.flip_y(screen_x, screen_y));
        set_current_mouse_world(pos);
        let hit = self.wheel_hit(pos);
        let event = Event::MouseWheel {
            pos,
            delta_y,
            delta_x,
            modifiers,
        };
        if let Some(path) = hit {
            dispatch_event(&mut self.root, &path, &event, pos);
        }
    }

    /// Snapshot the entire widget tree for the inspector.
    pub fn collect_inspector_nodes(&self) -> Vec<InspectorNode> {
        let mut out = Vec::new();
        collect_inspector_nodes(self.root.as_ref(), 0, Point::ORIGIN, &mut out);
        out
    }

    /// `true` while a widget is actively capturing the pointer — i.e. the
    /// user is mid-drag (a window edge, slider thumb, scrollbar, etc.).
    /// Used by the demo harness to throttle expensive per-frame snapshots
    /// (the inspector tree walk) during interactions; the snapshot can
    /// safely defer until the user releases without changing the visible
    /// outcome (the underlying widget tree topology doesn't change during
    /// a drag, only the widgets' bounds).
    pub fn has_captured_pointer(&self) -> bool {
        self.captured.is_some()
    }

    /// Serialize the widget tree — types, bounds, depth, properties — as JSON.
    ///
    /// Produces a flat array of nodes in paint-order DFS.  Suitable for writing
    /// to a file and diffing between runs to verify layout stability.  Used by
    /// the demo harness's debug hotkey.
    pub fn dump_tree_json(&self) -> String {
        let nodes = self.collect_inspector_nodes();
        let mut s = String::from("[\n");
        for (i, n) in nodes.iter().enumerate() {
            let props_json = n
                .properties
                .iter()
                .map(|(k, v)| format!("{:?}: {:?}", k, v))
                .collect::<Vec<_>>()
                .join(", ");
            s.push_str(&format!(
                "  {{\"type\":{:?},\"depth\":{},\"x\":{:.2},\"y\":{:.2},\"w\":{:.2},\"h\":{:.2},\"props\":{{{}}}}}",
                n.type_name, n.depth,
                n.screen_bounds.x, n.screen_bounds.y,
                n.screen_bounds.width, n.screen_bounds.height,
                props_json,
            ));
            if i + 1 < nodes.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push(']');
        s
    }

    /// The child-index path from the root to the focused widget, if any
    /// (C#'s `Focused` / `ContainsFocus` reduce to "is this path, or a
    /// prefix of it").
    pub fn focused_path(&self) -> Option<&[usize]> {
        self.focus.as_deref()
    }

    /// Returns `true` if any widget currently holds keyboard focus.
    /// Used by the render loop to schedule cursor-blink repaints.
    pub fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// Call when the cursor leaves the window to clear hover state.
    ///
    /// A drag holding the capture owns the pointer until its button comes
    /// up, wherever the pointer went, so it is not told the pointer left:
    /// the `(-1, -1)` sentinel would reach the captured widget as a real
    /// move and snap its drag, throwing a window dragged by its title bar or
    /// an edge at the corner of the screen (agg-sharp's
    /// `OutOfViewMouseCapture.IsRealPointerExit`, `dragInFlight`). The
    /// release's hover refresh clears hover once the drag ends.
    pub fn on_mouse_leave(&mut self) {
        crate::animation::note_user_input();
        if self.captured.is_some() {
            return;
        }
        self.resolve_tracked_paths();
        crate::cursor::reset_cursor_icon();
        self.dispatch_pointer_move(Point::new(-1.0, -1.0), false);
    }

    // --- Touch ingestion ---
    //
    // Raw touches go into the multi-touch gesture recogniser; widgets
    // read `current_multi_touch()` each frame.  The primary finger is
    // ALSO replayed through the `on_mouse_*` entry points by the
    // core-owned `TouchMouseEmu` (see `crate::touch_emulation`), so
    // widgets that only understand mouse input keep working and
    // platform shells forward raw touches only.  Coordinates are the
    // same physical-pixel Y-down units the mouse entry points accept.
    // --- Private helpers ---

    /// If the click path passes through a `Window` widget, move that window to
    /// the end of its parent's children list so it paints on top of siblings.
    /// All stored paths (focus, hovered, captured, plus the clicked path itself)
    /// are updated to reflect the new index.
    fn maybe_bring_to_front(&mut self, clicked_path: &mut [usize]) {
        // Walk the clicked path and record the deepest Window encountered.
        // At each step we descend into children[idx]; after descending, if the
        // new node is a Window we record (parent_path, win_idx).  We keep
        // scanning so a nested Window (unlikely but possible) wins.
        let mut node: &dyn Widget = self.root.as_ref();
        let mut window_info: Option<(Vec<usize>, usize)> = None; // (parent_path, win_idx)
        for (depth, &idx) in clicked_path.iter().enumerate() {
            let children = node.children();
            if idx >= children.len() {
                break;
            }
            // A `TabView`'s children have fixed places: a page isn't raised.
            let is_page = node.type_name() == "TabView";
            node = &*children[idx];
            if node.type_name() == "Window" && !is_page {
                // parent_path = clicked_path[..depth], win_idx = idx
                window_info = Some((clicked_path[..depth].to_vec(), idx));
            }
        }

        let (parent_path, win_idx) = match window_info {
            Some(x) => x,
            None => return,
        };

        // Check there's actually a sibling to leapfrog.
        let Some(n) =
            widget_at_path(&mut self.root, &parent_path).map(|parent| parent.children().len())
        else {
            return;
        };
        if win_idx >= n - 1 {
            return;
        } // already at front

        // Move the window to the end of its parent's children (mutable pass).
        if let Some(parent) = widget_at_path(&mut self.root, &parent_path) {
            let child = parent.children_mut().remove(win_idx);
            parent.children_mut().push(child);
        }
        let new_idx = n - 1;
        let depth = parent_path.len(); // depth at which the window index sits

        // Update any stored path whose element at `depth` was affected by the move.
        fn shift_path(p: &mut [usize], depth: usize, old: usize, new: usize) {
            if p.len() > depth {
                let i = p[depth];
                if i == old {
                    p[depth] = new;
                } else if i > old && i <= new {
                    // Siblings that were after the removed window shift left by 1.
                    p[depth] -= 1;
                }
            }
        }
        shift_path(clicked_path, depth, win_idx, new_idx);
        if let Some(ref mut p) = self.focus {
            shift_path(p, depth, win_idx, new_idx);
        }
        if let Some(ref mut p) = self.hovered {
            shift_path(p, depth, win_idx, new_idx);
        }
        if let Some(ref mut p) = self.hover_chain {
            shift_path(p, depth, win_idx, new_idx);
        }
        if let Some(ref mut p) = self.captured {
            shift_path(p, depth, win_idx, new_idx);
        }
    }

    #[inline]
    /// Convert a platform-supplied physical Y-down coordinate into
    /// ON-SCREEN logical Y-up space.  The on-screen keyboard panel tests
    /// against this; widget-tree dispatch then calls
    /// [`keyboard_scroll::lift_to_world`](super::keyboard_scroll::lift_to_world)
    /// to map it into root logical space (unlifted layout space).
    fn flip_y(&self, x: f64, y_down: f64) -> Point {
        // Same effective scale used for layout / paint so event coords
        // arrive in the same logical space the widget tree was laid out in.
        let scale = crate::ux_scale::effective_scale().max(1e-6);
        let lx = x / scale;
        let ly_down = y_down / scale;
        Point::new(lx, self.viewport_height - ly_down)
    }

    fn compute_hit(&self, pos: Point) -> Option<Vec<usize>> {
        self.routed_hit(pos, tree::HitFor::Pointer)
    }

    /// Start the central tooltip controller's frame from the current hover
    /// path: the deepest hovered widget whose [`Widget::tooltip_text`] is
    /// `Some` supplies the widget tip (its index-path identity + text),
    /// anchored at the pointer.
    fn begin_tooltip_controller_frame(&self) {
        let found = self.hovered.as_deref().and_then(|path| {
            tooltip_target::deepest_tipped(self.root.as_ref(), path, current_mouse_world())
        });
        let (target, owner) = match found {
            Some((identity, text, owner)) => (Some((identity, text)), owner),
            None => (None, None),
        };
        crate::widgets::tooltip::controller::begin_frame(target, owner, current_mouse_world());
    }

    /// After a pointer move: tell the tooltip controller which widget would
    /// now supply the tip, so it asks a reactive shell for a frame when that
    /// changed (`controller::note_hover_target`).
    fn note_tooltip_hover(&self) {
        let identity = self.hovered.as_deref().and_then(|path| {
            tooltip_target::deepest_tipped(self.root.as_ref(), path, current_mouse_world())
                .map(|(identity, ..)| identity)
        });
        crate::widgets::tooltip::controller::note_hover_target(identity.as_deref());
    }

    /// Test hook: run the central tooltip pass without a full paint (no
    /// `DrawCtx` needed, so no popup-row offers). Mirrors what
    /// [`paint`](Self::paint) does around the tree paint, so a test can drive
    /// hover + clock + this and then assert controller state.
    #[cfg(test)]
    pub fn update_tooltips_for_test(&self) {
        crate::widgets::tooltip::begin_tooltip_frame(self.viewport_size);
        self.begin_tooltip_controller_frame();
        crate::widgets::tooltip::controller::finish_frame();
    }

    fn dispatch_mouse_move(&mut self, pos: Point) {
        self.dispatch_pointer_move(pos, true);
    }

    /// Hover update plus the move itself; `to_capture` is false for the
    /// pointer-leave sentinel, which a captured widget never receives.
    fn dispatch_pointer_move(&mut self, pos: Point, to_capture: bool) {
        let new_hit = self.compute_hit(pos);
        // If the hovered widget changed, clear the old one, unless a drag's
        // capture is on its branch (`hover_clear_target`). The clear goes
        // with the old leaf's own leave, before any enter (`hover_chain.rs`).
        let hover_changed = new_hit != self.hovered;
        let to_clear = self.hover_clear_target(new_hit.as_deref());
        self.update_hover_chain_clearing(new_hit.as_deref(), Some(pos), to_clear);
        if hover_changed {
            self.store_hovered(new_hit.clone());
        }

        let event = Event::MouseMove { pos };
        if let Some(ref cap_path) = self.captured.clone() {
            // Captured widget always receives the real position, regardless of
            // whether the cursor is over it — this is what keeps a slider
            // tracking the cursor when dragged outside its bounds.
            if to_capture {
                dispatch_event(&mut self.root, cap_path, &event, pos);
            }
        } else if let Some(path) = new_hit {
            dispatch_event(&mut self.root, &path, &event, pos);
        }
        // After the move reached the widget: one that tips the item under the
        // pointer (a tree view's rows) updates which item that is on this move.
        self.note_tooltip_hover();
    }

    /// Lift the focused widget above the on-screen keyboard panel so
    /// typing never disappears behind it.  No-op when already visible.
    pub fn ensure_focused_visible_above_keyboard(&mut self) {
        super::keyboard_scroll::ensure_focused_visible_above_keyboard(
            self.focus.as_deref(),
            self.viewport_size.width,
            self.root.as_mut(),
        );
    }

    /// Focus the first focusable widget in paint order.
    ///
    /// Apps whose root is a game/canvas widget need this at startup:
    /// [`on_key_up`](Self::on_key_up) only routes to the focused widget
    /// (there is no unconsumed-key fallback for releases), so held-key
    /// state tracking breaks until the user clicks or tabs. Calling this
    /// right after building the app gives that widget key delivery from
    /// the first frame. No-op when nothing is focusable.
    pub fn focus_first(&mut self) {
        if self.focus.is_none() {
            self.advance_focus(true);
        }
    }
}
