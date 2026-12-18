//! Pointer gestures that only exist in hosted-card mode (see
//! [`super::hosted`]): dragging a card's edge to resize it (the bands are
//! in `hosted_resize.rs`), and raising the card the user presses to the
//! top of the paint order.
//!
//! [`NodeEditor::hosted_preview_event`] is the editor's
//! `Widget::preview_event`: the framework offers it a press before the
//! card's body widget sees it, so a press on a slider or text field inside
//! a card selects and raises the card (as a press anywhere in a MatterCAD
//! node card does, through agg-sharp's `MouseDown` firing on every widget
//! under the pointer) while the slider still gets the press.
//!
//! [`NodeEditor::hosted_on_event`] runs at the start of the editor's
//! `on_event`, before the regular handlers in `events.rs`; it consumes
//! only the resize gesture and otherwise lets the event continue, so a
//! press on a card still selects and drags it as on a simplified card.
//!
//! [`NodeEditor::hosted_widget_ids_at`] names the body widgets under a
//! right press for the node menu's `NodeContextPress` (`popup.rs`).
//!
//! [`NodeEditor::cancel_hosted_resize`] is Escape during a resize, called
//! from `events.rs` `on_key_down` beside the editor's other drag cancels.

use agg_gui::{Event, EventResult, MouseButton, Widget};

use super::hosted_resize::{edge_at, ResizeDrag, ResizeEdge};
use super::NodeEditor;
use crate::draw::{NodeLayoutInfo, NODE_WIDTH};
use crate::model::NodeId;

impl NodeEditor {
    /// True while a card's edge is being dragged.
    pub(super) fn hosted_resizing(&self) -> bool {
        self.hosted.resize.is_some()
    }

    /// Escape during a card's edge resize: the card goes back to its size
    /// and top at the press ([`super::hosted_resize::ResizeDrag::restore`],
    /// skipped when the pointer never moved) and the resize ends, so the
    /// rest of the gesture sizes nothing. False when no resize is in
    /// flight.
    ///
    /// The restore is a content change, so it drops the whole cached
    /// canvas at once ([`NodeEditor::invalidate_canvas`]) rather than
    /// leaving it to the full layout the draw request brings, as a live
    /// resize move does.
    pub(super) fn cancel_hosted_resize(&mut self) -> bool {
        let Some(drag) = self.hosted.resize.take() else {
            return false;
        };
        let mut model = self.model.lock().unwrap();
        if drag.moved {
            drag.restore(&mut *model);
        }
        model.on_drag_cancelled();
        drop(model);
        if drag.moved {
            self.invalidate_canvas();
        }
        agg_gui::animation::request_draw();
        true
    }

    /// End a resize where it is, keeping the size it gave the card: the
    /// release, another press or a lost pointer capture. Tells the host
    /// `on_drag_ended`. False when no resize is in flight.
    pub(super) fn end_hosted_resize(&mut self) -> bool {
        if self.hosted.resize.take().is_none() {
            return false;
        }
        self.model.lock().unwrap().on_drag_ended();
        agg_gui::animation::request_draw();
        true
    }

    /// The card a press at `canvas` lands on, top first, and the resize
    /// band it is in (`None`: the drawn card). A card's drawn body beats
    /// the band of a card beneath it and the other way round, so the
    /// topmost of the two takes the press.
    fn hosted_hit(
        &self,
        layouts: &[NodeLayoutInfo],
        canvas: [f64; 2],
    ) -> Option<(NodeId, Option<ResizeEdge>)> {
        layouts.iter().rev().find_map(|l| {
            if l.body_contains(canvas) {
                return Some((l.node_id, None));
            }
            let g = self.hosted.cards.get(&l.node_id)?;
            let bottom = l.top_left[1] - l.size[1];
            let local = [canvas[0] - l.top_left[0], canvas[1] - bottom];
            let edge = edge_at(l.size[0], l.size[1], g.vertical.is_some(), local)?;
            Some((l.node_id, Some(edge)))
        })
    }

    /// Preview of a press routed into the hosted layer: a left press on a
    /// card's body or title bar selects the card (the same rule as a press
    /// that reaches the editor: Shift adds, a press on a selected card keeps
    /// the selection) and raises it (unless `with_raise_on_click(false)`).
    /// Sockets and the resize band are left to
    /// the editor's own handlers. A right press raises the card too (its
    /// selection and menu are the editor's, `events.rs`), so the card a
    /// menu is for is the one on top. Never consumes. Raising only changes
    /// `hosted.order` (and requests a frame); the layer adopts it at the next
    /// layout, so the press in flight still reaches the widget it was
    /// hit-tested to. That layout can run before the release: agg-gui's
    /// pointer capture follows the pressed widget itself, not its child
    /// index, so the moves and the release still reach it after the re-sort
    /// and a button in a lower card works on the first click.
    pub(super) fn hosted_preview_event(&mut self, event: &Event) -> EventResult {
        let Event::MouseDown {
            pos,
            button: button @ (MouseButton::Left | MouseButton::Right),
            modifiers,
        } = event
        else {
            return EventResult::Ignored;
        };
        if self.hosted.factory.is_none() || self.overlay.is_some() || self.popup.is_open() {
            return EventResult::Ignored;
        }
        let canvas = self.local_to_canvas(*pos);
        let layouts = self.snapshot_layouts();
        let Some((id, None)) = self.hosted_hit(&layouts, canvas) else {
            return EventResult::Ignored;
        };
        if !self.hosted.cards.contains_key(&id) || self.press_socket(&layouts, canvas).is_some() {
            return EventResult::Ignored;
        }
        if *button == MouseButton::Right {
            self.raise_card(id);
            return EventResult::Ignored;
        }
        let before = self.selected.clone();
        if !modifiers.shift && !self.selected.contains(&id) {
            self.selected.clear();
        }
        self.selected.insert(id);
        if self.selected != before {
            self.notify_primary_selection(Some(id));
            self.invalidate_canvas();
            agg_gui::animation::request_draw();
        }
        self.raise_card(id);
        EventResult::Ignored
    }

    /// The [`agg_gui::Widget::id`]s of the widgets in `node`'s hosted body
    /// under `local` (editor-local), innermost first, the body last;
    /// widgets without an id are skipped. Empty when `node` has no hosted
    /// card or `local` misses its body (the title bar, the bottom pad, a
    /// socket the card claims the pointer for). The
    /// walk is agg-gui's own pointer hit test from the body down, through
    /// the layer's pan/zoom and the card's and body's offsets, so it names
    /// the widgets a press there reaches.
    pub(super) fn hosted_widget_ids_at(&self, node: NodeId, local: agg_gui::Point) -> Vec<String> {
        let Some(layer) = super::hosted::layer_in_ref(&self.children) else {
            return Vec::new();
        };
        let Some(card) = layer.card(node) else {
            return Vec::new();
        };
        let Some(body) = card.children().first() else {
            return Vec::new();
        };
        let lb = layer.bounds();
        let (mut x, mut y) = (local.x - lb.x, local.y - lb.y);
        if let Some(t) = layer.child_transform() {
            t.inverse_transform(&mut x, &mut y);
        }
        let (cb, bb) = (card.bounds(), body.bounds());
        // A socket zone over the body takes the press, not the row under it
        // (agg-gui's dispatch stops there too).
        if card.claims_pointer_exclusively(agg_gui::Point::new(x - cb.x, y - cb.y)) {
            return Vec::new();
        }
        let at = agg_gui::Point::new(x - cb.x - bb.x, y - cb.y - bb.y);
        let Some(path) = agg_gui::widget::hit_test_subtree(body.as_ref(), at) else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        let mut w: &dyn Widget = body.as_ref();
        ids.extend(w.id().map(str::to_string));
        for i in path {
            w = w.children()[i].as_ref();
            ids.extend(w.id().map(str::to_string));
        }
        ids.reverse();
        ids
    }

    /// Hosted-card handling ahead of the regular handlers: `Some` when the
    /// event was used up here.
    pub(super) fn hosted_on_event(&mut self, event: &Event) -> Option<EventResult> {
        self.hosted.factory.as_ref()?;
        match event {
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.end_drag_for_press();
                let canvas = self.local_to_canvas(*pos);
                let layouts = self.snapshot_layouts();
                let (id, edge) = self.hosted_hit(&layouts, canvas)?;
                let card = self.hosted.cards.get(&id)?;
                let min_height = card.vertical.unwrap_or(0.0);
                let layout = layouts.iter().find(|l| l.node_id == id)?;
                let (start_height, start_top) = (layout.size[1], layout.top_left[1]);
                self.raise_card(id);
                // A socket straddling the edge keeps its outer half.
                let edge = edge.filter(|_| self.press_socket(&layouts, canvas).is_none())?;
                let start_width = self.model.lock().unwrap().node_width(id);
                self.hosted.resize = Some(ResizeDrag {
                    node: id,
                    edge,
                    start_width: start_width.unwrap_or(NODE_WIDTH),
                    start_height,
                    start_top,
                    start_canvas: canvas,
                    min_height,
                    min_width: self.hosted.min_width,
                    title_height: self.hosted.title_height,
                    moved: false,
                });
                self.model.lock().unwrap().on_drag_started();
                Some(EventResult::Consumed)
            }
            Event::MouseMove { pos } => {
                let drag = self.hosted.resize.as_mut()?;
                drag.moved = true;
                let drag = *drag;
                let canvas = self.local_to_canvas(*pos);
                drag.apply(&mut *self.model.lock().unwrap(), canvas);
                agg_gui::animation::request_draw();
                Some(EventResult::Consumed)
            }
            Event::MouseUp { .. } => self.end_hosted_resize().then_some(EventResult::Consumed),
            _ => None,
        }
    }
}
