//! Mouse / wheel / keyboard handlers for [`NodeEditor`].
//!
//! Split out of `widget/mod.rs` (which kept `paint` and the `Widget`
//! trait dispatcher) so each file stays under the 800-line guardrail.
//! As a submodule of `widget`, this file retains direct access to
//! `NodeEditor`'s private fields and helper methods.
//!
//! The state machine lives in [`super::CanvasState`]; transitions
//! happen here on mouse down / move / up.

use agg_gui::widgets::EditorKind;
use agg_gui::{EventResult, Key, Modifiers, MouseButton, Point};

use crate::draw::NodeLayoutInfo;
use crate::model::{EditorHint, NodeId, PropertyValue};

use super::add_menu::CLICK_SLOP;
use super::collapse_snap::snap_single_node;
use super::overlay_editors::scrub_value;

/// Window for double-click detection in milliseconds — matches the
/// constant `agg_gui::widgets::window::DBL_CLICK_MS` so a click in a
/// Window title bar and a click in a node title bar feel identical.
const DBL_CLICK_MS: u128 = 500;

/// Horizontal distance (logical px) a NumberDrag press must travel
/// before it counts as a scrub rather than a click. Mirrors
/// `DragValue::DRAG_THRESHOLD` so the row control feels identical to the
/// standalone widget.
const PROP_DRAG_THRESHOLD: f64 = 3.0;

use super::{CanvasState, InteractionMode, NodeEditor, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};

/// Zoom sensitivity of a left-drag in [`InteractionMode::Zoom`]:
/// `scale *= exp(dy * ZOOM_DRAG_RATE)`. NodeDesigner uses
/// `exp(-dy * 0.005)` on a **top-down** dy; our `dy` is Y-up, so the
/// sign flips and dragging *up* zooms in on both sides.
const ZOOM_DRAG_RATE: f64 = 0.005;

impl NodeEditor {
    pub(super) fn on_mouse_down(
        &mut self,
        pos: Point,
        button: MouseButton,
        modifiers: Modifiers,
    ) -> EventResult {
        let canvas_pos = self.local_to_canvas(pos);
        let layouts = self.snapshot_layouts();
        // Another press (middle, right) during a band ends the band first,
        // so the selection is never left half-previewed; one during a card
        // drag or scrub ends it where it is (`canvas_state.rs`).
        self.cancel_rubber_band();
        self.end_drag_for_press();

        match button {
            MouseButton::Left => {
                // Pan / Zoom modes take the left button away from the
                // nodes entirely (NodeDesigner suppresses node
                // interaction while either is active), so this test
                // comes before every hit-test below.
                match self.mode {
                    InteractionMode::Pan => {
                        // The user is taking the view: abandon any fit
                        // tween before capturing the start offset, or
                        // the drag would be measured from a view the
                        // animation is still moving.
                        self.cancel_view_animation();
                        self.interaction = CanvasState::PanningCanvas {
                            start_offset: self.canvas_offset,
                            start_local: pos,
                            menu_on_click: false,
                        };
                        return EventResult::Consumed;
                    }
                    InteractionMode::Zoom => {
                        self.cancel_view_animation();
                        self.interaction = CanvasState::ZoomingCanvas {
                            start_scale: self.canvas_scale,
                            start_local: pos,
                            anchor_canvas: canvas_pos,
                        };
                        return EventResult::Consumed;
                    }
                    InteractionMode::Select => {}
                }
                if self.space_held {
                    self.cancel_view_animation();
                    self.interaction = CanvasState::PanningCanvas {
                        start_offset: self.canvas_offset,
                        start_local: pos,
                        menu_on_click: false,
                    };
                    return EventResult::Consumed;
                }
                // Control (Cmd on a Mac) with the left button on empty canvas
                // takes the view, as MatterCAD's NodeEditor does: it pans, or
                // with Alt as well it zooms. Before the socket test: a socket
                // hangs half outside its window, and the held modifier means
                // the view, not a noodle. A press on a window keeps it.
                // With Shift as well it is a toggling rubber band instead
                // (`rubber_band.rs`).
                if (modifiers.ctrl || agg_gui::platform::command_modifier_pressed(modifiers))
                    && !modifiers.shift
                    && self.hit_node(&layouts, canvas_pos).is_none()
                {
                    self.cancel_view_animation();
                    self.interaction = if modifiers.alt {
                        CanvasState::ZoomingCanvas {
                            start_scale: self.canvas_scale,
                            start_local: pos,
                            anchor_canvas: canvas_pos,
                        }
                    } else {
                        CanvasState::PanningCanvas {
                            start_offset: self.canvas_offset,
                            start_local: pos,
                            menu_on_click: false,
                        }
                    };
                    return EventResult::Consumed;
                }
                if let Some((node_id, socket)) = self.press_socket(&layouts, canvas_pos) {
                    // A press on an output starts a noodle; on an empty
                    // input it drags backwards; on a connected input it
                    // picks that input's noodle up, dragged from its
                    // source (NodeDesigner's "grab the input end of the
                    // wire"). See `connect`.
                    return self.begin_connection(&layouts, node_id, &socket, canvas_pos, pos);
                }
                // Property row?
                if let Some((node_id, prop)) = self.hit_property(&layouts, canvas_pos) {
                    // Enum row: the segmented strip picks a variant (see
                    // `enum_row.rs`). Before the text branch below — an
                    // enum value is a string, and free-typing it would
                    // escape the variant set.
                    if let Some(r) = self.handle_enum_row_click(&prop, node_id, canvas_pos[0]) {
                        return r;
                    }
                    if let PropertyValue::Number(start) = prop.current {
                        self.selected.clear();
                        self.selected.insert(node_id);
                        self.notify_primary_selection(Some(node_id));
                        // Resolve the numeric editor contract. Slider rows
                        // keep the immediate-scrub NodeDesigner behaviour;
                        // every other numeric row (explicit NumberDrag or
                        // the implicit default) follows the DragValue
                        // contract — threshold, step snap, click-to-edit.
                        let attrs = prop.editor_kind.as_ref().and_then(|k| k.number_attrs());
                        let is_slider = matches!(prop.editor_kind, Some(EditorKind::Slider(_)));
                        // Step snapping is a NumberDrag-only behaviour. Slider
                        // rows keep their historical *continuous* scrub even
                        // when a step attr is present, so gate the step on
                        // `!is_slider` — otherwise `scrub_value` would quantise
                        // a slider drag and contradict the `DraggingProperty`
                        // doc ("Slider rows ... no step snapping").
                        let step = if is_slider {
                            None
                        } else {
                            attrs.and_then(|a| a.step.or(if a.integer { Some(1.0) } else { None }))
                        };
                        let decimals = attrs
                            .map(|a| {
                                if a.integer {
                                    0
                                } else {
                                    a.max_decimal_places.map(|n| n as usize).unwrap_or(2)
                                }
                            })
                            .unwrap_or(2);
                        // Fall back to the NumberAttrs range when the model's
                        // PropertyView didn't carry an explicit min/max. These
                        // two sources can disagree — a host could set a
                        // PropertyView min above the NumberAttrs max — yielding
                        // an inverted `min > max` pair. `scrub_value` resolves
                        // that deliberately (pins to max, no panic); see its
                        // docs. The debug_assert here surfaces the
                        // contradiction at its source during development.
                        let min = prop.min.or_else(|| attrs.and_then(|a| a.min));
                        let max = prop.max.or_else(|| attrs.and_then(|a| a.max));
                        debug_assert!(
                            match (min, max) {
                                (Some(mn), Some(mx)) => mn <= mx,
                                _ => true,
                            },
                            "numeric row {:?} has inverted bounds: min {:?} > max {:?}",
                            prop.name,
                            min,
                            max
                        );
                        self.interaction = CanvasState::DraggingProperty {
                            node_id,
                            prop_name: prop.name.clone(),
                            start_value: start,
                            start_local_x: pos.x,
                            min,
                            max,
                            step,
                            decimals,
                            // Slider scrubs from the first pixel; NumberDrag
                            // waits for the 3px threshold so a plain click
                            // can open the inline editor instead.
                            dragging: is_slider,
                            scrubbed: false,
                            click_to_edit: !is_slider,
                            // Canvas-space editor pill rect, so a click-to-edit
                            // release drops the inline editor exactly over it.
                            pill_rect: [
                                prop.top_left[0],
                                prop.top_left[1],
                                prop.size[0],
                                prop.size[1],
                            ],
                        };
                        self.model.lock().unwrap().on_drag_started();
                        return EventResult::Consumed;
                    }
                    if let PropertyValue::Bool(b) = prop.current {
                        self.model.lock().unwrap().set_property(
                            node_id,
                            &prop.name,
                            PropertyValue::Bool(!b),
                        );
                        // Toggle flip changes both the editor's pill
                        // paint AND the visible-row set (other rows
                        // gate on this property's value via the host
                        // visibility hook). Force a redraw so the
                        // change actually shows up on screen.
                        agg_gui::animation::request_draw();
                        return EventResult::Consumed;
                    }
                    // Color row with the `Color` editor hint opens the
                    // ColorWheelPicker dialog as a floating overlay.
                    if matches!(prop.editor, Some(EditorHint::Color)) {
                        if let PropertyValue::Color(rgba) = prop.current {
                            self.open_color_picker(node_id, prop.name.clone(), rgba);
                            return EventResult::Consumed;
                        }
                    }
                    // Text row opens a single-line text editor as a
                    // floating overlay — mirrors the colour-picker route.
                    if let PropertyValue::Text(current) = &prop.current {
                        self.selected.clear();
                        self.selected.insert(node_id);
                        self.notify_primary_selection(Some(node_id));
                        let pill_rect = [
                            prop.top_left[0],
                            prop.top_left[1],
                            prop.size[0],
                            prop.size[1],
                        ];
                        self.open_text_editor(
                            node_id,
                            prop.name.clone(),
                            current.clone(),
                            pill_rect,
                        );
                        return EventResult::Consumed;
                    }
                }
                if let Some(node_id) = self.hit_node(&layouts, canvas_pos) {
                    // (Chevron click is consumed by `ChevronWidget` —
                    // a real child of the node header — before it ever
                    // reaches this canvas-space dispatcher.  The
                    // resulting "collapse this node" signal is drained
                    // in `NodeEditor::layout`.)
                    if hit_title_bar(&layouts, node_id, canvas_pos, self.title_height_of(node_id)) {
                        let now = agg_gui::clock::now();
                        let is_double = self
                            .last_click
                            .as_ref()
                            .map(|(prev_pos, prev_time)| {
                                let dt = now.duration_since(*prev_time).as_millis();
                                let dx = (pos.x - prev_pos.x).abs();
                                let dy = (pos.y - prev_pos.y).abs();
                                dt <= DBL_CLICK_MS && dx < 6.0 && dy < 6.0
                            })
                            .unwrap_or(false);
                        if is_double {
                            self.last_click = None;
                            // Give the host first crack at the
                            // double-click: it may navigate into a
                            // subgraph / drill into a component. Only
                            // when it declines (returns false) do we
                            // apply the built-in collapse toggle.
                            let handled = self.model.lock().unwrap().on_node_activated(node_id);
                            if !handled {
                                self.toggle_collapsed(node_id);
                            }
                            return EventResult::Consumed;
                        }
                        self.last_click = Some((pos, now));
                    }
                    if !modifiers.shift && !self.selected.contains(&node_id) {
                        self.selected.clear();
                    }
                    self.selected.insert(node_id);
                    self.notify_primary_selection(Some(node_id));
                    self.begin_drag_node(node_id, canvas_pos);
                    self.model.lock().unwrap().on_drag_started();
                    return EventResult::Consumed;
                }
                // Empty canvas: a click clears the selection (unless
                // Shift), a drag is a rubber band — decided on release.
                self.begin_rubber_band(pos, canvas_pos, modifiers);
                EventResult::Consumed
            }
            MouseButton::Middle => {
                self.cancel_view_animation();
                self.interaction = CanvasState::PanningCanvas {
                    start_offset: self.canvas_offset,
                    start_local: pos,
                    menu_on_click: false,
                };
                EventResult::Consumed
            }
            MouseButton::Right => {
                self.popup_canvas_pos = canvas_pos;
                // Right-click on a node selects it and offers a
                // node-context menu (the host's, or Delete + Add Node
                // submenu); on
                // empty canvas, the plain Add-Node menu opens. As in a
                // file browser, a right-click on a node that is already
                // selected keeps the whole selection, so the menu's
                // Delete acts on all of it; on any other node it
                // selects just that node (Shift adds it instead).
                if let Some(node_id) = self.hit_node(&layouts, canvas_pos) {
                    if !modifiers.shift && !self.selected.contains(&node_id) {
                        self.selected.clear();
                    }
                    self.selected.insert(node_id);
                    self.notify_primary_selection(Some(node_id));
                    // A right press raises the card as a left press does.
                    self.raise_card(node_id);
                    if !self.rebuild_popup_for_node_context(node_id, pos) {
                        // The host's menu for this node is empty.
                        agg_gui::animation::request_draw();
                        return EventResult::Consumed;
                    }
                } else if self.add_menu.right_drag_pan {
                    // Pans while it drags; a click opens the add menu on
                    // release (`on_mouse_up`), as NodeDesigner does.
                    self.cancel_view_animation();
                    self.interaction = CanvasState::PanningCanvas {
                        start_offset: self.canvas_offset,
                        start_local: pos,
                        menu_on_click: true,
                    };
                    return EventResult::Consumed;
                } else {
                    self.open_add_menu(pos);
                    return EventResult::Consumed;
                }
                self.popup.open_at(pos);
                // Opening the popup must invalidate or the menu will
                // not paint until the next unrelated event triggers a
                // redraw.
                agg_gui::animation::request_draw();
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    pub(super) fn on_mouse_move(&mut self, pos: Point) -> EventResult {
        let canvas_pos = self.local_to_canvas(pos);
        // Every non-Idle branch below mutates visible state — pan
        // offset, dragged node positions, in-flight wire endpoint,
        // or a property value displayed inside a node.  Reactive
        // hosts (AtomArtist's native shell, the agg-gui demo) sleep
        // the event loop until `animation::wants_draw()` returns
        // true, so each handler must claim a redraw or its mutation
        // will never appear on screen between mouse events.  Hover
        // (`Idle`) deliberately does NOT claim — keeping plain
        // pointer motion free of repaints matches agg-gui's demo.
        //
        // Snap-layout's drag path needs the full layout snapshot
        // (every node's canvas rect) to compute alignment / spacing
        // targets.  Grab it BEFORE the match's mutable borrow of
        // `self.interaction` — the snapshot helper takes `&self` and
        // borrow-checker can't see that the immutable read finishes
        // before the closure body runs otherwise. A pan or zoom drag reads
        // no card, and its moves come every frame, so it skips the snapshot
        // (which reads every node and socket from the model). A rubber band
        // moves no card either: it tests the cards' rects from the canvas
        // paint's last read of them (`paint_cache.rs`), which it leaves valid.
        let view_drag = matches!(
            self.interaction,
            CanvasState::PanningCanvas { .. } | CanvasState::ZoomingCanvas { .. }
        );
        let band_read =
            matches!(self.interaction, CanvasState::RubberBand { .. }).then(|| self.paint_read());
        let layouts_snapshot = if view_drag || band_read.is_some() {
            Vec::new()
        } else {
            self.snapshot_layouts()
        };
        let snap_on = agg_gui::snap::is_enabled() && self.hosted.snap_guides;
        // A pan / zoom drag in flight owns the view for as long as it
        // lasts. The presses above already cancelled the tween; this
        // catches a fit started *during* a drag (a host toolbar can push
        // `FitToContent` at any moment) rather than letting the two
        // write the same fields on alternating frames.
        if matches!(
            self.interaction,
            CanvasState::PanningCanvas { .. } | CanvasState::ZoomingCanvas { .. }
        ) {
            self.cancel_view_animation();
        }
        // A pan or zoom step changes the view alone, and a rubber band's
        // step only the band and the rings: their frames keep the cards as
        // they are (`view_frames.rs`).
        let mut view_step = false;
        let result = match &mut self.interaction {
            CanvasState::PanningCanvas {
                start_offset,
                start_local,
                ..
            } => {
                self.canvas_offset = [
                    start_offset[0] + (pos.x - start_local.x),
                    start_offset[1] + (pos.y - start_local.y),
                ];
                // Hosts that map an outside-the-editor pointer into
                // canvas space (a library panel dragging onto the
                // canvas) need the live pan, not just the zoom.
                self.model
                    .lock()
                    .unwrap()
                    .on_canvas_pan_changed(self.reported_pan());
                view_step = true;
                EventResult::ConsumedQuiet
            }
            CanvasState::ZoomingCanvas {
                start_scale,
                start_local,
                anchor_canvas,
            } => {
                // Y-up: `dy > 0` means the pointer moved UP the screen,
                // which zooms in — the same gesture NodeDesigner gets
                // from `exp(-dy * 0.005)` on a top-down dy.
                let dy = pos.y - start_local.y;
                let anchor = *anchor_canvas;
                let press = *start_local;
                let scale = (*start_scale * (dy * ZOOM_DRAG_RATE).exp()).clamp(ZOOM_MIN, ZOOM_MAX);
                self.canvas_scale = scale;
                // Keep the canvas point that was under the press under
                // the press for the whole drag.
                self.canvas_offset = [press.x - anchor[0] * scale, press.y - anchor[1] * scale];
                {
                    let mut model = self.model.lock().unwrap();
                    model.on_canvas_pan_changed(self.reported_pan());
                    model.on_canvas_zoom_changed(scale);
                }
                view_step = true;
                EventResult::ConsumedQuiet
            }
            CanvasState::DraggingNode {
                ids,
                start_positions,
                start_canvas,
            } => {
                let dx = canvas_pos[0] - start_canvas[0];
                let dy = canvas_pos[1] - start_canvas[1];
                // Raw new positions (before snap).  `position` is the
                // node's top-left in canvas coords (Y-up: position[1]
                // is the TOP edge).
                let mut new_positions: Vec<[f64; 2]> = start_positions
                    .iter()
                    .map(|p0| [p0[0] + dx, p0[1] + dy])
                    .collect();
                // Snap pass — only for single-node drags.  Multi-node
                // drag would need to snap the bounding box of the
                // selection; that's a future extension.  Skipped
                // entirely when the global snap toggle is off, which
                // keeps the drag path cheap.
                if ids.len() == 1 && snap_on {
                    snap_single_node(ids[0], &mut new_positions[0], &layouts_snapshot);
                }
                let mut model = self.model.lock().unwrap();
                for (id, p) in ids.iter().zip(new_positions.iter()) {
                    model.set_node_position(*id, *p);
                }
                EventResult::Consumed
            }
            CanvasState::DrawingConnection { .. } => {
                self.update_connection_drag(&layouts_snapshot, pos, canvas_pos);
                EventResult::Consumed
            }
            CanvasState::DraggingProperty {
                node_id,
                prop_name,
                start_value,
                start_local_x,
                min,
                max,
                step,
                dragging,
                scrubbed,
                ..
            } => {
                let dx = pos.x - *start_local_x;
                // NumberDrag rows don't scrub until the pointer passes the
                // click/drag threshold — that reserved slack is what lets a
                // plain click fall through to the inline editor on release.
                if !*dragging {
                    if dx.abs() < PROP_DRAG_THRESHOLD {
                        // Still within the click zone — consume (we own the
                        // press) but leave the value untouched.
                        EventResult::Consumed
                    } else {
                        *dragging = true;
                        *scrubbed = true;
                        let value = scrub_value(*start_value, dx, *step, *min, *max);
                        let id = *node_id;
                        let name = prop_name.clone();
                        self.model.lock().unwrap().set_property(
                            id,
                            &name,
                            PropertyValue::Number(value),
                        );
                        EventResult::Consumed
                    }
                } else {
                    *scrubbed = true;
                    let value = scrub_value(*start_value, dx, *step, *min, *max);
                    let id = *node_id;
                    let name = prop_name.clone();
                    self.model.lock().unwrap().set_property(
                        id,
                        &name,
                        PropertyValue::Number(value),
                    );
                    EventResult::Consumed
                }
            }
            CanvasState::RubberBand { .. } => {
                let cards = band_read.as_ref().map_or(&[][..], |r| &r.layouts[..]);
                if self.drag_rubber_band(cards, pos, canvas_pos) {
                    // Only the band and the rings changed: a view frame.
                    view_step = true;
                    EventResult::ConsumedQuiet
                } else {
                    // Still a click: nothing moved on screen, so no frame.
                    return EventResult::ConsumedQuiet;
                }
            }
            CanvasState::Idle => EventResult::Ignored,
        };
        if view_step {
            self.request_view_draw();
        } else if result.is_consumed() {
            agg_gui::animation::request_draw();
        }
        if matches!(self.interaction, CanvasState::Idle) {
            self.update_socket_hover(&layouts_snapshot, canvas_pos);
        }
        result
    }

    pub(super) fn on_mouse_up(
        &mut self,
        pos: Point,
        button: MouseButton,
        _modifiers: Modifiers,
    ) -> EventResult {
        let canvas_pos = self.local_to_canvas(pos);
        let state = std::mem::replace(&mut self.interaction, CanvasState::Idle);
        if state.reports_drag() {
            self.model.lock().unwrap().on_drag_ended();
        }
        match (button, state) {
            (
                MouseButton::Left | MouseButton::Middle,
                state @ CanvasState::DrawingConnection { .. },
            ) => {
                self.finish_connection(pos, canvas_pos, state);
                EventResult::Consumed
            }
            (_, CanvasState::DraggingNode { .. }) => {
                // Drag ended — clear any snap guides the drag handler
                // wrote during the move, then force a repaint.
                //
                // The canvas retains its painted pixels in a GL FBO
                // backbuffer that's only re-rasterised when the
                // fingerprint changes (model state, selection, etc.).
                // Clearing the guide list doesn't touch the
                // fingerprint, so without an explicit invalidate the
                // next paint blits the cached image — including the
                // stale guides drawn during the drag.  Invalidate +
                // request_draw together ensure the next frame
                // re-rasters with an empty guide list and the host
                // event loop wakes up to paint it.
                agg_gui::snap::clear_guides();
                self.backbuffer.invalidate();
                agg_gui::animation::request_draw();
                EventResult::Consumed
            }
            (
                MouseButton::Right,
                CanvasState::PanningCanvas {
                    start_local,
                    menu_on_click: true,
                    ..
                },
            ) => {
                if (pos.x - start_local.x).hypot(pos.y - start_local.y) < CLICK_SLOP {
                    self.open_add_menu(pos);
                }
                EventResult::Consumed
            }
            (_, CanvasState::PanningCanvas { .. }) | (_, CanvasState::ZoomingCanvas { .. }) => {
                EventResult::Consumed
            }
            (_, state @ CanvasState::RubberBand { .. }) => {
                self.finish_rubber_band(state, pos);
                EventResult::Consumed
            }
            (
                _,
                CanvasState::DraggingProperty {
                    node_id,
                    prop_name,
                    start_value,
                    min,
                    max,
                    step,
                    decimals,
                    dragging,
                    click_to_edit,
                    pill_rect,
                    ..
                },
            ) => {
                // A NumberDrag press released before the drag threshold is
                // a plain click → open the inline keyboard editor. Slider
                // rows (and any drag that scrubbed) fall through — the
                // value already committed live during the move.
                if click_to_edit && !dragging {
                    self.open_number_editor(
                        node_id,
                        prop_name,
                        start_value,
                        min,
                        max,
                        step,
                        decimals,
                        pill_rect,
                    );
                }
                EventResult::Consumed
            }
            (_, _) => EventResult::Ignored,
        }
    }

    pub(super) fn on_wheel(
        &mut self,
        pos: Point,
        delta_y: f64,
        _modifiers: Modifiers,
    ) -> EventResult {
        if delta_y == 0.0 {
            return EventResult::Ignored;
        }
        // The wheel is always live, whatever the mode — so it is also
        // always a user view move, and always beats the tween.
        self.cancel_view_animation();
        let canvas_before = self.local_to_canvas(pos);
        // One wheel notch (`delta_y == ±1`) is exactly one ZOOM_STEP; a
        // trackpad's fractional notches zoom proportionally, so the view
        // tracks the fingers instead of stepping 10 % per 2 px event.
        let factor = ZOOM_STEP.powf(delta_y);
        let new_scale = (self.canvas_scale * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        if (new_scale - self.canvas_scale).abs() < 1e-9 {
            // Zoom clamped — nothing visible changed, so don't
            // claim a redraw.  Still Consumed so the host's
            // outer scroll handler doesn't bubble the wheel up.
            return EventResult::Consumed;
        }
        self.canvas_offset = [
            pos.x - canvas_before[0] * new_scale,
            pos.y - canvas_before[1] * new_scale,
        ];
        self.canvas_scale = new_scale;
        {
            // A cursor-anchored zoom moves the pan too, so both hooks
            // fire — under one lock, so a host that recomputes from the
            // pair never sees a half-updated view.
            let mut model = self.model.lock().unwrap();
            model.on_canvas_pan_changed(self.reported_pan());
            model.on_canvas_zoom_changed(new_scale);
        }
        // The view alone changed (`view_frames.rs`); quiet, so the
        // dispatcher asks for no other draw.
        self.request_view_draw();
        EventResult::ConsumedQuiet
    }

    pub(super) fn on_key_down(&mut self, key: &Key, mods: Modifiers) -> EventResult {
        // Escape cancels whichever drag is in flight before the host sees it.
        if *key == Key::Escape
            && (self.cancel_rubber_band()
                || self.cancel_connection()
                || self.cancel_hosted_resize()
                || self.cancel_drag())
        {
            return EventResult::Consumed;
        }
        if let Some(result) = self.add_menu_key_down(key, mods) {
            return result;
        }
        match key {
            Key::Char(' ') => {
                self.space_held = true;
                EventResult::Consumed
            }
            Key::Delete | Key::Backspace => {
                // Backspace is the canonical "delete selection" key on
                // macOS; Delete on Windows / Linux. Accepting both keeps
                // the muscle memory consistent across platforms. The host
                // may hand the key elsewhere
                // (`NodeGraphModel::can_delete_from_keyboard`).
                let allowed = self.model.lock().unwrap().can_delete_from_keyboard();
                if allowed && self.delete_selection() {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            _ => EventResult::Ignored,
        }
    }

    pub(super) fn on_key_up(&mut self, key: &Key, _mods: Modifiers) -> EventResult {
        if let Key::Char(' ') = key {
            self.space_held = false;
            return EventResult::Consumed;
        }
        EventResult::Ignored
    }

    pub(super) fn notify_primary_selection(&self, id: Option<NodeId>) {
        self.reported_primary.set(id);
        self.model.lock().unwrap().on_primary_selection_changed(id);
    }
}

// The floating overlay editors (`open_color_picker`, `open_text_editor`,
// `open_number_editor`) plus the shared numeric helpers live in
// `overlay_editors.rs` to keep this file under the 800-line guardrail.

/// True when `canvas_pos` lands inside the title-bar strip of the given
/// node's layout. The title bar occupies the top `title_height` of the
/// node body in canvas-space (Y-up: `top_left.y` is the top edge):
/// [`crate::draw::TITLE_HEIGHT`] on a simplified card, the editor's
/// `card_title_height` on a hosted one.
fn hit_title_bar(
    layouts: &[NodeLayoutInfo],
    node_id: NodeId,
    canvas_pos: [f64; 2],
    title_height: f64,
) -> bool {
    let Some(l) = layouts.iter().find(|l| l.node_id == node_id) else {
        return false;
    };
    let x0 = l.top_left[0];
    let x1 = x0 + l.size[0];
    let y_top = l.top_left[1];
    let y_bot = y_top - title_height;
    canvas_pos[0] >= x0 && canvas_pos[0] <= x1 && canvas_pos[1] >= y_bot && canvas_pos[1] <= y_top
}
