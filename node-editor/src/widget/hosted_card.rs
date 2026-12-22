//! The widgets of hosted-card mode (see [`super::hosted`]).
//!
//! ```text
//! NodeEditor
//! ├── NodeWidget*            — simplified cards (nodes the factory declined)
//! └── HostedLayer            — editor-sized, child_transform = pan/zoom
//!     └── HostedCard*        — canvas-space bounds, chrome + sockets
//!         └── host body      — the factory's widget, under the title bar
//! ```
//!
//! The layer is the last child of the editor so hosted cards paint over
//! the simplified ones, and the cards inside it are kept in the editor's
//! z-order (last-clicked on top). Each card paints its own sockets, so a
//! card on top hides the sockets of a card beneath it. Neither the layer
//! nor the card consumes events: anything the body ignores bubbles to the
//! editor, which owns selection, node drags, noodles and menus. A press the
//! body does take still selects and raises its card, through the editor's
//! `Widget::preview_event` (`hosted_events.rs`).
//!
//! Each card paints into a retained layer of its own (agg-gui's cached
//! `GlFbo` backbuffer, rasterised at the zoom it is shown at), grown past
//! the card by its shadow, selection ring and sockets. A pan composites the
//! layers at their new places instead of painting every card's widgets again
//! (`view_frames.rs`). While a zoom moves, the layers are composited stretched
//! from the scale they were rasterised at (agg-gui's
//! `Widget::retained_layer_may_stretch`), softer but at a composite's cost;
//! [`ZOOM_SETTLE`] after the zoom last changed the layer drops them, so each
//! card rasterises once more, crisp at the scale the zoom came to rest at. The
//! editor drops every card's layer whenever it would have drawn its whole
//! canvas again (`NodeEditor::invalidate_canvas`), a card's own events drop
//! its layer through agg-gui's dispatch, and a card whose chrome changes
//! drops its own.

use agg_gui::widget::{BackbufferKind, BackbufferSpec, BackbufferState};
use agg_gui::widgets::window::{
    paint_chrome_border, paint_chrome_shadow, paint_chrome_title_bar, ChromeStyle,
};
use agg_gui::{Color, DrawCtx, Event, EventResult, Insets, Point, Rect, Size, TransAffine, Widget};

use std::time::Duration;

use web_time::Instant;

use crate::draw::{SocketSide, NODE_BOTTOM_PAD, NODE_RADIUS, ROW_HEIGHT, TITLE_HEIGHT};
use crate::model::{BadgeSeverity, NodeId, NodeView};

use super::badge_tip::BadgeTip;
use super::hosted::{card_height, CardGeom, HostedNodeBody, SocketAnchorFn};
use super::hosted_resize::edge_at;

/// `type_name` of the layer — how the editor finds it among its children.
pub(crate) const LAYER_TYPE_NAME: &str = "NodeEditorHostedLayer";
const TITLE_FONT_SIZE: f64 = 13.0;

/// How long after the zoom last changed the cards are rasterised again at
/// the new scale (see the module docs): past the gap between a wheel's
/// notches, so a zoom in progress stays a composite per frame.
pub const ZOOM_SETTLE: Duration = Duration::from_millis(150);

/// The canvas layer: editor-sized, applying the pan/zoom to every card.
pub(crate) struct HostedLayer {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    offset: [f64; 2],
    scale: f64,
    /// The zoom the cards' layers were last rasterised at.
    raster_scale: f64,
    /// When the stretched cards are rasterised again ([`ZOOM_SETTLE`]
    /// after the zoom last changed); `None` while none is stretched.
    settle_at: Option<Instant>,
}

impl HostedLayer {
    pub fn new() -> Self {
        Self {
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
            children: Vec::new(),
            offset: [0.0, 0.0],
            scale: 1.0,
            raster_scale: 1.0,
            settle_at: None,
        }
    }

    /// Match the editor's size and its current pan/zoom. A zoom away from
    /// the scale the cards were rasterised at stretches their layers until
    /// it settles (see the module docs).
    pub fn set_view(&mut self, size: Size, offset: [f64; 2], scale: f64) {
        self.bounds = Rect::new(0.0, 0.0, size.width, size.height);
        self.offset = offset;
        if scale != self.scale {
            let stretch = scale != self.raster_scale;
            self.for_each_card(|card| card.stretch = stretch);
            self.settle_at = stretch.then(|| agg_gui::clock::now() + ZOOM_SETTLE);
        }
        self.scale = scale;
    }

    /// Whether the stretched cards are due to be rasterised again.
    pub fn settle_due(&self) -> bool {
        self.settle_at.is_some_and(|at| agg_gui::clock::now() >= at)
    }

    /// Run `f` on every card.
    fn for_each_card(&mut self, mut f: impl FnMut(&mut HostedCard)) {
        for card in self
            .children
            .iter_mut()
            .filter_map(|c| c.as_any_mut()?.downcast_mut::<HostedCard>())
        {
            f(card);
        }
    }

    pub fn clear(&mut self) {
        self.children.clear();
    }

    /// Drop the cards of nodes that are gone.
    pub fn retain_nodes(&mut self, nodes: &[NodeView]) {
        self.children.retain(|c| {
            card_of(c.as_ref()).is_some_and(|k| nodes.iter().any(|n| n.id == k.node_id))
        });
    }

    pub fn push_card(&mut self, card: HostedCard) {
        self.children.push(Box::new(card));
    }

    pub fn card(&self, id: NodeId) -> Option<&HostedCard> {
        self.children
            .iter()
            .filter_map(|c| card_of(c.as_ref()))
            .find(|k| k.node_id == id)
    }

    pub fn card_mut(&mut self, id: NodeId) -> Option<&mut HostedCard> {
        self.children
            .iter_mut()
            .filter_map(|c| c.as_any_mut()?.downcast_mut::<HostedCard>())
            .find(|k| k.node_id == id)
    }

    /// Drop every card's retained layer, so each paints afresh, crisp at
    /// the current zoom.
    pub fn invalidate_cards(&mut self) {
        self.for_each_card(|card| {
            card.backbuffer.invalidate();
            card.stretch = false;
        });
        self.raster_scale = self.scale;
        self.settle_at = None;
    }

    /// Ring the cards `ringed` names and no others, between full layouts
    /// (a rubber band's preview, `rubber_band.rs`). Only a card whose ring
    /// changes paints afresh; nothing is laid out.
    pub fn set_rings(&mut self, ringed: impl Fn(NodeId) -> bool) {
        self.for_each_card(|card| {
            let selected = ringed(card.node_id);
            if card.chrome.selected != selected {
                card.chrome.selected = selected;
                card.backbuffer.invalidate();
            }
        });
    }

    /// Order the cards bottom → top as `order` lists them.
    pub fn sort_by_order(&mut self, order: &[NodeId]) {
        self.children.sort_by_key(|c| {
            card_of(c.as_ref())
                .and_then(|k| order.iter().position(|n| *n == k.node_id))
                .unwrap_or(usize::MAX)
        });
    }
}

fn card_of(w: &dyn Widget) -> Option<&HostedCard> {
    w.as_any()?.downcast_ref::<HostedCard>()
}

impl Widget for HostedLayer {
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn type_name(&self) -> &'static str {
        LAYER_TYPE_NAME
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
    fn enforce_integer_bounds(&self) -> bool {
        false
    }
    /// `screen = canvas * scale + offset`, the transform the editor paints
    /// its grid and noodles with.
    fn child_transform(&self) -> Option<TransAffine> {
        let mut m = TransAffine::new_scaling_uniform(self.scale);
        m.translate(self.offset[0], self.offset[1]);
        Some(m)
    }
    /// The editor lays the cards out; keep the size it gave.
    fn layout(&mut self, _available: Size) -> Size {
        Size::new(self.bounds.width, self.bounds.height)
    }
    /// A settled zoom rasterises the stretched cards again, before they
    /// paint (the layer paints nothing of its own).
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {
        if self.settle_due() {
            self.invalidate_cards();
        }
    }
    /// The settling zoom's frame asks to be drawn, which re-rasterises the
    /// editor's layer and so reaches [`Widget::paint`] above.
    fn needs_draw(&self) -> bool {
        self.settle_due() || self.children.iter().any(|c| c.needs_draw())
    }
    fn next_draw_deadline(&self) -> Option<Instant> {
        let children = self
            .children
            .iter()
            .filter_map(|c| c.next_draw_deadline())
            .min();
        match (self.settle_at, children) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    /// Only a point over a card belongs to the layer, so empty canvas
    /// reaches the editor directly. So does a card's resize band (outside
    /// the drawn card), even where it lies over a card beneath: the cards
    /// are walked top first, as the editor resolves a press.
    fn hit_test(&self, local_pos: Point) -> bool {
        let (mut x, mut y) = (local_pos.x, local_pos.y);
        if let Some(t) = self.child_transform() {
            t.inverse_transform(&mut x, &mut y);
        }
        for c in self.children.iter().rev() {
            let b = c.bounds();
            let vertical = card_of(c.as_ref()).is_some_and(|k| k.resize_vertically);
            if edge_at(b.width, b.height, vertical, [x - b.x, y - b.y]).is_some() {
                return false;
            }
            if x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height {
                return true;
            }
        }
        false
    }
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// Width of a selected card's ring, in card units.
const SELECTION_RING_WIDTH: f64 = 3.0;
/// Gap between the card's edge and the ring's inside, in card units.
const SELECTION_RING_GAP: f64 = 0.5;
/// The soft glow round a selected card's ring: one band per entry, each a
/// unit wide and further out than the last, in the ring's colour at that
/// opacity, so the ring fades into the canvas rather than stopping hard.
const SELECTION_GLOW: [f32; 4] = [0.35, 0.22, 0.12, 0.05];

/// How far a selected card's ring and glow reach past its edge, in card units.
const SELECTION_REACH: f64 =
    SELECTION_RING_GAP + SELECTION_RING_WIDTH + SELECTION_GLOW.len() as f64;

/// A selected card's ring: a 3 unit outline in the theme's accent just
/// outside the card, its inside half a unit beyond the card's edge, so it
/// covers neither the card's border nor its content, wide enough to read at
/// a glance among unselected cards; round it a soft glow of the same colour
/// fades out over four units. In card units, so ring and glow scale with
/// the zoom as the card does. Both follow the card's corners (concentric,
/// the radius grown by the same distance).
fn paint_selection_ring(ctx: &mut dyn DrawCtx, w: f64, h: f64, color: Color) {
    let ring_out = SELECTION_RING_GAP + SELECTION_RING_WIDTH;
    for (i, alpha) in SELECTION_GLOW.iter().enumerate() {
        let out = ring_out + i as f64 + 0.5;
        ctx.set_stroke_color(Color::rgba(color.r, color.g, color.b, color.a * alpha));
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.rounded_rect(-out, -out, w + 2.0 * out, h + 2.0 * out, NODE_RADIUS + out);
        ctx.stroke();
    }
    let out = SELECTION_RING_WIDTH * 0.5 + SELECTION_RING_GAP;
    ctx.set_stroke_color(color);
    ctx.set_line_width(SELECTION_RING_WIDTH);
    ctx.begin_path();
    ctx.rounded_rect(-out, -out, w + 2.0 * out, h + 2.0 * out, NODE_RADIUS + out);
    ctx.stroke();
}

/// How far past the card's left or right edge a socket on it reaches, and
/// above and below its centre (less a multi-input's stretch): the field
/// diamond's half size and its outline, the largest of the shapes
/// (`socket_style::draw_socket`), with a unit to spare.
const SOCKET_REACH: f64 =
    crate::socket_style::DIAMOND_HALF_SIZE + 2.0 * crate::socket_style::SOCKET_OUTLINE_WIDTH;

/// One socket as the card paints it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardSocket {
    pub side: SocketSide,
    /// Distance from the card's top edge.
    pub from_top: f64,
    pub color: Color,
    pub shape: crate::socket_style::SocketShape,
    /// [`crate::socket_style::multi_input_stretch`] of a multi-input.
    pub stretch: f64,
}

/// What the card's chrome shows, refreshed by every editor layout.
/// A hosted card's drop shadow, in canvas units: how far it blurs out, its
/// offset (Y up) and its colour (`None`: the theme's window shadow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardShadow {
    pub blur: f64,
    pub offset: [f64; 2],
    pub color: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CardChrome {
    pub title: String,
    pub title_color: Color,
    pub body: Color,
    pub border: Color,
    pub label: Color,
    pub selected: bool,
    pub badge: Option<(BadgeSeverity, Color)>,
    pub sockets: Vec<CardSocket>,
    pub style: crate::socket_style::NoodleStyle,
    /// `false` while the editor's sockets are off: none are drawn, but
    /// they keep their hit area.
    pub draw_sockets: bool,
    /// The editor's socket hit box, half extents in card units (`None`:
    /// the round [`SOCKET_HIT_RADIUS`]).
    pub socket_hit: Option<[f64; 2]>,
    /// The host's card shadow (`None`: agg-gui's window shadow).
    pub shadow: Option<CardShadow>,
}

/// A hosted card: chrome and sockets around the host's body widget.
pub struct HostedCard {
    pub(crate) node_id: NodeId,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    socket_anchor: Option<SocketAnchorFn>,
    pub(crate) chrome: CardChrome,
    /// The card has top and bottom resize bands (see `hosted_resize.rs`).
    pub(crate) resize_vertically: bool,
    /// Height of the title bar, set by every `layout_card`.
    pub(crate) title_height: f64,
    /// The card's retained layer (see the module docs).
    backbuffer: BackbufferState,
    /// The layer may be composited stretched: a zoom has not settled yet.
    stretch: bool,
}

impl HostedCard {
    pub(crate) fn new(node_id: NodeId, body: HostedNodeBody) -> Self {
        Self {
            node_id,
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
            children: vec![body.widget],
            socket_anchor: body.socket_anchor,
            chrome: CardChrome {
                title: String::new(),
                title_color: Color::rgba(0.3, 0.3, 0.3, 1.0),
                body: Color::rgba(0.2, 0.2, 0.2, 1.0),
                border: Color::rgba(0.1, 0.1, 0.1, 1.0),
                label: Color::rgba(1.0, 1.0, 1.0, 1.0),
                selected: false,
                badge: None,
                sockets: Vec::new(),
                style: Default::default(),
                draw_sockets: true,
                socket_hit: None,
                shadow: None,
            },
            resize_vertically: false,
            title_height: TITLE_HEIGHT,
            backbuffer: BackbufferState::new(),
            stretch: false,
        }
    }

    /// Say `reason` while the pointer rests on the `!` badge (`None`: the
    /// card has no badge). Called once the card has its size.
    pub(crate) fn set_badge_reason(&mut self, reason: Option<&str>) {
        let [cx, cy] =
            crate::draw_error::badge_center_in_title_bar(self.bounds.width, self.title_height, 1.0);
        let center = [cx, cy + self.bounds.height - self.title_height];
        self.children.truncate(1);
        if let Some(reason) = reason {
            self.children
                .push(Box::new(BadgeTip::new(center, 1.0, reason)));
        }
    }

    /// Show `chrome`, painting the card afresh if it changed.
    pub(crate) fn set_chrome(&mut self, chrome: CardChrome) {
        if self.chrome != chrome {
            self.chrome = chrome;
            self.backbuffer.invalidate();
        }
    }

    /// Draw or hide the sockets, painting the card afresh if that changed.
    pub(crate) fn set_draw_sockets(&mut self, show: bool) {
        if self.chrome.draw_sockets != show {
            self.chrome.draw_sockets = show;
            self.backbuffer.invalidate();
        }
    }

    /// How far the card's paint reaches past its bounds, in card units: its
    /// shadow, its selection ring and its sockets, each with a unit to spare
    /// for anti-aliasing. The retained layer is grown by this much.
    fn paint_outsets(&self) -> Insets {
        let style = self.style(&agg_gui::current_visuals());
        let blur = style.shadow_blur.max(0.0);
        // `ChromeStyle`'s shadow offset is Y down.
        let (dx, dy) = (style.shadow_dx, style.shadow_dy);
        let ring = SELECTION_REACH;
        let mut out = Insets {
            left: (blur - dx).max(ring),
            right: (blur + dx).max(ring),
            top: (blur - dy).max(ring),
            bottom: (blur + dy).max(ring),
        };
        if self.chrome.draw_sockets {
            let h = self.bounds.height;
            for s in &self.chrome.sockets {
                match s.side {
                    SocketSide::Input => out.left = out.left.max(SOCKET_REACH),
                    SocketSide::Output => out.right = out.right.max(SOCKET_REACH),
                }
                let reach = SOCKET_REACH + s.stretch.max(0.0);
                let cy = h - s.from_top;
                out.top = out.top.max(cy + reach - h);
                out.bottom = out.bottom.max(reach - cy);
            }
        }
        Insets {
            left: out.left + 1.0,
            right: out.right + 1.0,
            top: out.top + 1.0,
            bottom: out.bottom + 1.0,
        }
    }

    /// The node this card shows.
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// Lay the body out at `width` under a `title_height` title bar,
    /// measure it, and place the sockets.
    pub(crate) fn layout_card(
        &mut self,
        node: &NodeView,
        width: f64,
        title_height: f64,
    ) -> CardGeom {
        self.title_height = title_height;
        let body = &mut self.children[0];
        let measured = body.measure_min_height(width).max(0.0);
        let got = body.layout(Size::new(width, measured));
        let body_h = measured.max(got.height);
        if body_h > measured {
            body.layout(Size::new(width, body_h));
        }
        body.set_bounds(Rect::new(0.0, NODE_BOTTOM_PAD, width, body_h));

        let mut sockets = Vec::new();
        let named = node
            .outputs
            .iter()
            .map(|s| (s, SocketSide::Output))
            .chain(node.inputs.iter().map(|s| (s, SocketSide::Input)));
        for (i, (s, side)) in named.enumerate() {
            let anchor = self
                .socket_anchor
                .as_ref()
                .and_then(|f| f(self.children[0].as_ref(), &s.name));
            let (edge, from_body_top) = anchor.unwrap_or((side, ROW_HEIGHT * (i as f64 + 0.5)));
            sockets.push((s.name.clone(), edge, title_height + from_body_top));
        }
        CardGeom {
            width,
            height: card_height(body_h, title_height),
            sockets,
            vertical: None,
        }
    }

    fn style(&self, v: &agg_gui::Visuals) -> ChromeStyle {
        let mut style = ChromeStyle::from_visuals(v);
        style.corner_radius = NODE_RADIUS;
        style.title_height = self.title_height;
        style.body_color = self.chrome.body;
        // Selection leaves the border alone: the ring round the card says it.
        style.border_color = self.chrome.border;
        style.title_color = self.chrome.title_color;
        style.title_text_color = self.chrome.label;
        if let Some(shadow) = self.chrome.shadow {
            style.shadow_blur = shadow.blur;
            style.shadow_dx = shadow.offset[0];
            // `ChromeStyle`'s offset is Y down.
            style.shadow_dy = -shadow.offset[1];
            if let Some(color) = shadow.color {
                style.shadow_color = color;
            }
        }
        style
    }
}

impl Widget for HostedCard {
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn type_name(&self) -> &'static str {
        "HostedCard"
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
    fn enforce_integer_bounds(&self) -> bool {
        false
    }
    fn properties(&self) -> Vec<(&'static str, String)> {
        vec![
            ("node_id", self.node_id.0.to_string()),
            ("title", self.chrome.title.clone()),
            ("selected", self.chrome.selected.to_string()),
        ]
    }
    /// The editor lays the card out (`layout_card`); keep its size.
    fn layout(&mut self, _available: Size) -> Size {
        Size::new(self.bounds.width, self.bounds.height)
    }

    fn backbuffer_spec(&mut self) -> BackbufferSpec {
        BackbufferSpec {
            kind: BackbufferKind::GlFbo,
            cached: true,
            alpha: 1.0,
            outsets: self.paint_outsets(),
            rounded_clip: None,
        }
    }

    fn backbuffer_state_mut(&mut self) -> Option<&mut BackbufferState> {
        Some(&mut self.backbuffer)
    }

    fn retained_layer_may_stretch(&self) -> bool {
        self.stretch
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let (w, h) = (self.bounds.width, self.bounds.height);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let v = ctx.visuals();
        let style = self.style(&v);
        paint_chrome_shadow(ctx, w, h, &style);
        // The body fills the whole card, title strip included, and the
        // title colour lies over it (agg-sharp `WindowWidget.DrawBody`), so
        // a translucent title tint reads as a tint of the body rather than
        // of the canvas and shadow beneath the card. The title bar's top
        // corners share the body's radius, so they stay inside its edge.
        ctx.set_fill_color(style.body_color);
        ctx.begin_path();
        ctx.rounded_rect(0.0, 0.0, w, h, style.corner_radius);
        ctx.fill();
        paint_chrome_title_bar(
            ctx,
            0.0,
            h - self.title_height,
            w,
            &style,
            false,
            &self.chrome.title,
            TITLE_FONT_SIZE,
        );
        paint_chrome_border(ctx, w, h, &style);
        if self.chrome.selected {
            paint_selection_ring(ctx, w, h, v.accent);
        }
        if let Some((_, color)) = self.chrome.badge {
            crate::draw_error::draw_error_outline(
                ctx,
                1.0,
                1.0,
                (w - 2.0).max(0.0),
                (h - 2.0).max(0.0),
                NODE_RADIUS,
                1.0,
                color,
            );
            let title_h = self.title_height;
            let [cx, cy] = crate::draw_error::badge_center_in_title_bar(w, title_h, 1.0);
            crate::draw_error::draw_error_badge(ctx, [cx, cy + h - title_h], 1.0, color);
        }
    }

    /// Sockets go over the body (they straddle the card's edges), so they
    /// paint after the children.
    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        if !self.chrome.draw_sockets {
            return;
        }
        let (w, h) = (self.bounds.width, self.bounds.height);
        for s in &self.chrome.sockets {
            let cx = match s.side {
                SocketSide::Input => 0.0,
                SocketSide::Output => w,
            };
            let cy = h - s.from_top;
            let paint = crate::socket_style::SocketPaint {
                shape: s.shape,
                color: s.color,
                stretch: s.stretch,
                style: self.chrome.style,
                border: self.chrome.border,
            };
            crate::socket_style::draw_socket(ctx, [cx, cy], &paint);
        }
    }

    /// A socket (half of which lies over the body) belongs to the editor,
    /// not to whatever body widget sits under it: the card claims the point
    /// and, ignoring the event, lets it bubble up to the editor's socket
    /// handling. On the card the claim reaches no further in than
    /// [`crate::draw::SOCKET_INNER_REACH`] however far the graph is zoomed
    /// out, so a body widget beside an edge socket keeps its press; the
    /// editor's own press test (`NodeEditor::press_socket`) draws the same
    /// line. The resize bands lie outside the card, so the drawn card up to
    /// its edge is the body's.
    fn claims_pointer_exclusively(&self, p: Point) -> bool {
        let (w, h) = (self.bounds.width, self.bounds.height);
        let inside = (0.0..=w).contains(&p.x) && (0.0..=h).contains(&p.y);
        self.chrome.sockets.iter().any(|s| {
            let cx = match s.side {
                SocketSide::Input => 0.0,
                SocketSide::Output => w,
            };
            let center = [cx, h - s.from_top];
            crate::draw::socket_press_hit(center, [p.x, p.y], self.chrome.socket_hit, inside)
        })
    }

    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
}
