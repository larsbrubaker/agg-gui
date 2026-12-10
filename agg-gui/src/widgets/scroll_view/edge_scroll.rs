//! Edge auto-scroll: a [`ScrollView`] scrolls by itself while a descendant's
//! drag holds the pointer near (or past) one of its visible edges.
//!
//! A widget deep inside a scrolling page that drags something (a
//! [`ReorderList`](crate::widgets::ReorderList) row, a selection) cannot reach
//! the `ScrollView` above it: during its `on_event` its ancestors are
//! borrowed further up the dispatch. So the request goes through a
//! thread-local instead, and the view does the rest on its own:
//!
//! - The dragging widget calls [`request_edge_scroll`] when its drag starts
//!   and on each of its moves, and [`end_edge_scroll`] when the drag ends
//!   (released, cancelled or dropped). It says nothing about where it is.
//! - Every `ScrollView` sees the pointer events going to its descendants
//!   through `Widget::preview_event` (parent first), and keeps the last
//!   pointer position in its own local space. Its own scrolling never moves
//!   the view itself, so that position stays right while the pointer rests.
//!   Previews run root first, so the innermost view on the pointer's path
//!   that can scroll along an axis claims that axis last
//!   (`ScrollView::note_edge_pointer`); only the claimant scrolls it.
//! - A claim counts only for the drag whose event made it: claims and the
//!   request each carry the serial of the dispatch they were made in
//!   (`crate::widget::event_root::dispatch_serial`), and a view scrolls an
//!   axis only when its claim was made in the dispatch that last renewed the
//!   request. A view the pointer merely passed through earlier (a sideways
//!   carousel beside the page, a page the drag is not even in) holds a claim
//!   from an older dispatch and stays put. So the request must be made while
//!   the drag handles its pointer event, as `ReorderList` does.
//! - At each layout, while a request stands, the claiming view measures how
//!   deep into the [`EdgeScroll::zone`] at an edge of its viewport the
//!   pointer is and scrolls toward that edge at up to
//!   [`EdgeScroll::max_speed`] (proportional to the depth, full speed at or
//!   past the edge), timed on the UI clock ([`crate::clock`]). It asks for
//!   the next layout while it moves, so a resting pointer keeps scrolling.
//! - Scrolling moves the content under a pointer that did not move. The view
//!   calls [`crate::invalidate_cursor`], and `App::paint` re-delivers a move
//!   at the pointer's last position to the widget holding the capture
//!   (`App::refresh_cursor`): the dragging widget learns where the pointer
//!   now is in its own (moved) space, through the ordinary event path, with
//!   no knowledge of which ancestor scrolled.
//!
//! Offsets are whole pixels ([`ScrollbarAxis::clamp_offset`] rounds), so a
//! slow scroll carries its fractional part from frame to frame.
//!
//! [`ScrollbarAxis::clamp_offset`]: crate::widgets::scrollbar::ScrollbarAxis::clamp_offset

use std::cell::Cell;

use web_time::Instant;

use crate::event::Event;
use crate::geometry::Point;

use super::ScrollView;

/// Default depth (logical px) of the band inside each visible edge that
/// scrolls toward it.
pub const DEFAULT_EDGE_ZONE: f64 = 40.0;

/// Default top speed (logical px per second) of the edge auto-scroll.
pub const DEFAULT_EDGE_SPEED: f64 = 900.0;

/// The longest frame one auto-scroll step accounts for, so a stalled frame
/// does not jump the content.
const MAX_STEP_SECS: f64 = 0.1;

/// The step assumed for the first frame of an auto-scroll, which has no
/// previous frame to time from.
const FIRST_STEP_SECS: f64 = 1.0 / 60.0;

/// What a dragging widget asks of the `ScrollView`s around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeScroll {
    /// Depth (logical px) of the band inside each visible edge that scrolls.
    pub zone: f64,
    /// Speed (logical px per second) at the edge itself and beyond it.
    pub max_speed: f64,
}

impl Default for EdgeScroll {
    fn default() -> Self {
        Self {
            zone: DEFAULT_EDGE_ZONE,
            max_speed: DEFAULT_EDGE_SPEED,
        }
    }
}

thread_local! {
    /// The standing request and the dispatch that last renewed it.
    static REQUEST: Cell<Option<(EdgeScroll, u64)>> = const { Cell::new(None) };
    /// The view that scrolls each axis, `(view id, dispatch serial)`: the
    /// innermost one on that dispatch's pointer path that can scroll along
    /// it (id 0: none).
    static CLAIM_V: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static CLAIM_H: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
}

/// A drag wants the `ScrollView`s around the pointer to scroll when it nears
/// their edges. Call when the drag starts and on each of its moves (it asks
/// for a layout, where the views step); [`end_edge_scroll`] stops it.
///
/// Call it while handling the drag's pointer event: only the views that
/// event passed through may scroll for it (see the module docs). A call
/// outside event dispatch keeps the serial of the request it renews.
pub fn request_edge_scroll(request: EdgeScroll) {
    REQUEST.with(|r| {
        let serial = crate::widget::event_root::dispatch_serial()
            .or_else(|| r.get().map(|(_, s)| s))
            .unwrap_or(0);
        r.set(Some((request, serial)));
    });
    crate::animation::request_layout();
}

/// The drag that asked for [`request_edge_scroll`] ended.
pub fn end_edge_scroll() {
    REQUEST.with(|r| r.set(None));
}

/// The standing request, if a drag wants edge auto-scroll.
pub fn edge_scroll_request() -> Option<EdgeScroll> {
    REQUEST.with(|r| r.get()).map(|(request, _)| request)
}

/// One `ScrollView`'s side of the auto-scroll: its claim id, the last pointer
/// position it previewed and the stepping state.
pub(super) struct EdgeScrollState {
    id: u64,
    /// The last pointer position seen going to a descendant (local, Y-up).
    pointer: Option<Point>,
    /// When the last step ran, while the pointer is in a zone.
    last_step: Option<Instant>,
    /// Sub-pixel scroll not applied yet, per axis `(v, h)`.
    carry: (f64, f64),
}

impl EdgeScrollState {
    pub(super) fn new() -> Self {
        let id = NEXT_ID.with(|n| {
            let id = n.get();
            n.set(id + 1);
            id
        });
        Self {
            id,
            pointer: None,
            last_step: None,
            carry: (0.0, 0.0),
        }
    }

    fn rest(&mut self) {
        self.last_step = None;
        self.carry = (0.0, 0.0);
    }
}

impl ScrollView {
    /// A pointer event on its way to a descendant (`preview_event`): note
    /// where the pointer is, and claim each axis this view can scroll.
    pub(super) fn note_edge_pointer(&mut self, event: &Event) {
        let pos = match event {
            Event::MouseMove { pos } | Event::MouseDown { pos, .. } => *pos,
            _ => return,
        };
        self.edge.pointer = Some(pos);
        let Some(serial) = crate::widget::event_root::dispatch_serial() else {
            return;
        };
        let claim = (self.edge.id, serial);
        let (vw, vh) = self.viewport();
        if self.v.can_scroll(vh) {
            CLAIM_V.with(|c| c.set(claim));
        }
        if self.h.can_scroll(vw) {
            CLAIM_H.with(|c| c.set(claim));
        }
    }

    /// One layout's auto-scroll step (see the module docs). Returns whether
    /// the offsets moved.
    pub(super) fn step_edge_scroll(&mut self, vw: f64, vh: f64) -> bool {
        let (Some((request, serial)), Some(p)) = (REQUEST.with(|r| r.get()), self.edge.pointer)
        else {
            self.edge.rest();
            return false;
        };
        // Only a claim made in the dispatch that renewed the request counts.
        let mine = (self.edge.id, serial);
        let top = self.bounds.height;
        let bottom = top - vh;
        // Offsets grow toward the bottom and the right: the content's end.
        let v_speed = if CLAIM_V.with(|c| c.get()) == mine && self.v.can_scroll(vh) {
            -edge_speed(p.y, bottom, top, request)
        } else {
            0.0
        };
        let h_speed = if CLAIM_H.with(|c| c.get()) == mine && self.h.can_scroll(vw) {
            edge_speed(p.x, 0.0, vw, request)
        } else {
            0.0
        };
        if v_speed == 0.0 && h_speed == 0.0 {
            self.edge.rest();
            return false;
        }
        let now = crate::clock::now();
        let dt = self.edge.last_step.map_or(FIRST_STEP_SECS, |t| {
            now.saturating_duration_since(t)
                .as_secs_f64()
                .min(MAX_STEP_SECS)
        });
        self.edge.last_step = Some(now);
        let before = (self.v.offset, self.h.offset);
        self.v.offset += carry_whole(&mut self.edge.carry.0, v_speed * dt);
        self.h.offset += carry_whole(&mut self.edge.carry.1, h_speed * dt);
        self.v.offset = self.v.offset.clamp(0.0, self.v.max_scroll(vh));
        self.h.offset = self.h.offset.clamp(0.0, self.h.max_scroll(vw));
        let moved = (self.v.offset, self.h.offset) != before;
        let at_end = (v_speed < 0.0 && self.v.offset <= 0.0)
            || (v_speed > 0.0 && self.v.offset >= self.v.max_scroll(vh))
            || (h_speed < 0.0 && self.h.offset <= 0.0)
            || (h_speed > 0.0 && self.h.offset >= self.h.max_scroll(vw));
        if moved {
            self.stop_fling();
            // The content moved under a pointer that did not: the drag's
            // owner hears where the pointer now is (module docs).
            crate::cursor::invalidate_cursor();
        }
        if at_end && !moved {
            self.edge.rest();
        } else {
            crate::animation::request_layout();
        }
        moved
    }
}

/// Signed speed along one axis for a pointer at `pos` in a viewport spanning
/// `lo..hi`: positive toward `hi` when the pointer is in (or past) the band
/// inside `hi`, negative toward `lo` likewise, zero in between. The bands
/// never overlap, however small the viewport.
pub(crate) fn edge_speed(pos: f64, lo: f64, hi: f64, request: EdgeScroll) -> f64 {
    let zone = request.zone.min((hi - lo) * 0.5);
    if zone <= 0.0 {
        return 0.0;
    }
    if pos > hi - zone {
        request.max_speed * ((pos - (hi - zone)) / zone).min(1.0)
    } else if pos < lo + zone {
        -request.max_speed * ((lo + zone - pos) / zone).min(1.0)
    } else {
        0.0
    }
}

/// Add `amount` to `carry` and take out its whole-pixel part.
fn carry_whole(carry: &mut f64, amount: f64) -> f64 {
    *carry += amount;
    let whole = carry.trunc();
    *carry -= whole;
    whole
}

#[cfg(test)]
#[path = "edge_scroll_tests.rs"]
mod tests;
