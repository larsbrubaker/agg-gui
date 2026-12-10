//! `DocumentTabs` — the strip of closable, drag-reorderable document tabs an
//! editor shows above its documents (one tab per open file), as in VS Code,
//! Notepad++ or a browser.
//!
//! It is model-agnostic: the app owns the documents. A provider closure
//! answers the current tabs ([`DocumentTab`]: a stable id, the title, a
//! tooltip and the flags active / dirty / preview / missing) and is read
//! every layout and paint, so the strip always shows the app's live state;
//! what the user does comes back as a [`DocumentTabsEvent`] to the app's
//! handler, which changes its model (the strip never reorders or closes
//! anything itself). Unrelated to [`TabView`](crate::widgets::TabView), a
//! container that owns its pages.
//!
//! # Look
//!
//! - Tabs are [`MIN_TAB_WIDTH`]..[`MAX_TAB_WIDTH`] px wide, sized to their
//!   title, which is elided with "…" when it does not fit; the tooltip shows
//!   the full one.
//! - The active tab takes the document surface's colour
//!   ([`document_surface`]) with a 2 px accent line on top; a hovered tab is
//!   tinted.
//! - A preview tab's title is faux italic and dimmed; a missing file's title
//!   is struck through.
//! - The close × shows on the active and the hovered tab; a dirty tab shows a
//!   dot there instead, which turns into the × while the tab is hovered.
//! - A + button after the last tab asks for a new tab.
//! - Colours come from the theme's [`Visuals`]; icons
//!   are Font Awesome 4.7 code points drawn through the font's fallback
//!   chain, so pass a font built with
//!   [`with_standard_fallbacks`](crate::fonts::with_standard_fallbacks).
//!
//! # Gestures (`document_tabs/drag.rs`)
//!
//! - A left press on a tab activates it at once; a double click pins it
//!   (`Pin`, for a preview tab); a press on its × closes it, as does a
//!   middle click anywhere on it. A right click opens the context menu.
//! - **Drag to reorder.** A left press that travels more than
//!   [`DRAG_THRESHOLD`](crate::widgets::reorder_list::DRAG_THRESHOLD) lifts
//!   the tab: it follows the pointer along the strip (kept within the run of
//!   tabs), paints above the others, and the others slide out of its way to
//!   open the slot it would land in, the slot whose left edge is nearest the
//!   lifted tab's. The slot maths and the slide ease are
//!   [`ReorderList`](crate::widgets::ReorderList)'s, shared through
//!   `reorder_slots.rs`. Release in a new slot sends `Reorder { from, to }`
//!   (remove at `from`, insert at `to`); Escape or a lost pointer capture
//!   puts the tab back. Holding the pointer within the edge zone of the
//!   strip while dragging scrolls the strip toward that edge
//!   ([`edge_speed`](crate::widgets::scroll_view::edge_scroll), the same
//!   ramp a `ScrollView` uses), and the landing slot follows. A finger press
//!   only activates: touch emulation turns a finger drag into a pan, which
//!   never reorders or closes a tab.
//! - **Keyboard.** Ctrl+Shift+PageUp / PageDown (Cmd on macOS) moves the
//!   active tab one place left / right, sent as `Reorder` like a drop. The
//!   strip never takes focus, so it hears these keys only when the focused
//!   widget leaves them alone (`Widget::on_unconsumed_key`); an editor that
//!   eats them should forward them, or the app can bind them itself.
//! - The wheel (either axis) scrolls the strip sideways when the tabs do not
//!   fit, and the active tab is scrolled into view whenever it changes.
//!
//! # Context menu (`document_tabs/menu.rs`)
//!
//! The menu's entries are the app's: [`DocumentTabs::with_context_menu`]
//! builds them for the tab right-clicked. The strip hosts the
//! [`PopupMenu`](crate::widgets::PopupMenu) at the click point (modal while
//! open, painted as its global overlay) and sends the chosen action as
//! `MenuAction`, naming the tab by id and by its index at that moment, so an
//! action lands on the right document even if the tabs changed meanwhile.

use std::sync::Arc;

use web_time::Instant;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::text::{measure_text_metrics, Font};
use crate::theme::Visuals;
use crate::widget::Widget;
use crate::widgets::menu::MenuEntry;

mod drag;
mod menu;
mod paint;

/// Default height of the strip (logical px).
pub const DEFAULT_TAB_STRIP_HEIGHT: f64 = 32.0;
/// Narrowest a tab gets.
pub const MIN_TAB_WIDTH: f64 = 90.0;
/// Widest a tab gets; longer titles are elided.
pub const MAX_TAB_WIDTH: f64 = 240.0;

const DEFAULT_FONT_SIZE: f64 = 13.0;
const PAD_X: f64 = 12.0;
const CLOSE: f64 = 18.0;
const GAP_BEFORE_CLOSE: f64 = 6.0;
const PLUS_W: f64 = 32.0;
const WHEEL_STEP: f64 = 48.0;

/// One tab as the app describes it (see the module header).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocumentTab {
    /// Stable identity across reorders and closes (the app's document id).
    pub id: u64,
    /// The title shown (elided to fit).
    pub title: String,
    /// The hover tooltip, usually the full path; empty shows the title.
    pub tooltip: String,
    /// The tab whose document is showing.
    pub active: bool,
    /// Unsaved changes: a dot where the × goes.
    pub dirty: bool,
    /// A preview tab (replaced by the next file previewed): faux italic, dimmed.
    pub preview: bool,
    /// The file is gone from disk: struck through.
    pub missing: bool,
}

impl DocumentTab {
    pub fn new(id: u64, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            ..Self::default()
        }
    }
    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = tooltip.into();
        self
    }
    pub fn active(mut self, on: bool) -> Self {
        self.active = on;
        self
    }
    pub fn dirty(mut self, on: bool) -> Self {
        self.dirty = on;
        self
    }
    pub fn preview(mut self, on: bool) -> Self {
        self.preview = on;
        self
    }
    pub fn missing(mut self, on: bool) -> Self {
        self.missing = on;
        self
    }
}

/// What the user asked of the tabs. Indices are positions in the provider's
/// list as of the last layout.
#[derive(Clone, Debug, PartialEq)]
pub enum DocumentTabsEvent {
    /// Show this tab's document (a press on the tab).
    Activate(usize),
    /// Close this tab (its ×, or a middle click).
    Close(usize),
    /// Keep this tab open: a double click (turns a preview tab permanent).
    Pin(usize),
    /// Move the tab at `from` so it ends up at `to` (remove, then insert).
    Reorder { from: usize, to: usize },
    /// The + button.
    New,
    /// A context-menu entry was chosen for tab `id`, now at `index`.
    MenuAction {
        index: usize,
        id: u64,
        action: String,
    },
}

type TabsProvider = Box<dyn Fn() -> Vec<DocumentTab>>;
type EventHandler = Box<dyn FnMut(DocumentTabsEvent)>;
type MenuBuilder = Box<dyn Fn(usize, &DocumentTab) -> Vec<MenuEntry>>;

/// One laid-out tab: natural left edge and width in strip content
/// coordinates (before scrolling), where it is shown (sliding), and its
/// title as drawn.
#[derive(Clone, Debug)]
struct Slot {
    x: f64,
    w: f64,
    shown_x: f64,
    title: String,
}

/// The document tab strip (see the module header).
pub struct DocumentTabs {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    font: Arc<Font>,
    /// `font` slanted, kept in its own `Arc` across frames (the glyph cache
    /// keys on it).
    italic_font: Arc<Font>,
    font_size: f64,
    height: f64,
    new_button: bool,
    new_tab_tooltip: String,
    provider: TabsProvider,
    handler: EventHandler,
    menu_builder: Option<MenuBuilder>,

    tabs: Vec<DocumentTab>,
    slots: Vec<Slot>,
    /// Width of the run of tabs (without the + button).
    tabs_w: f64,
    content_w: f64,
    scroll_x: f64,
    hover: Option<usize>,
    hover_close: bool,
    hover_plus: bool,
    last_active: Option<u64>,
    tooltip: Option<String>,
    menu: Option<menu::TabMenu>,

    press: Option<drag::Press>,
    drag: Option<drag::Drag>,
    /// Tabs are sliding to their slots after a drop, cancel or reorder.
    settling: bool,
    last_slide: Option<Instant>,
    last_edge_step: Option<Instant>,
}

impl DocumentTabs {
    /// A strip drawing `tabs()` with `font` and reporting to `on_event`.
    pub fn new(
        font: Arc<Font>,
        tabs: impl Fn() -> Vec<DocumentTab> + 'static,
        on_event: impl FnMut(DocumentTabsEvent) + 'static,
    ) -> Self {
        let mut base = WidgetBase::new();
        base.h_anchor = HAnchor::STRETCH;
        base.v_anchor = VAnchor::FIT;
        let italic_font = Arc::new(font.variant_with_faux_style(true, false));
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            base,
            font,
            italic_font,
            font_size: DEFAULT_FONT_SIZE,
            height: DEFAULT_TAB_STRIP_HEIGHT,
            new_button: true,
            new_tab_tooltip: "New tab".to_owned(),
            provider: Box::new(tabs),
            handler: Box::new(on_event),
            menu_builder: None,
            tabs: Vec::new(),
            slots: Vec::new(),
            tabs_w: 0.0,
            content_w: 0.0,
            scroll_x: 0.0,
            hover: None,
            hover_close: false,
            hover_plus: false,
            last_active: None,
            tooltip: None,
            menu: None,
            press: None,
            drag: None,
            settling: false,
            last_slide: None,
            last_edge_step: None,
        }
    }

    /// The entries of the menu a right click on tab `index` opens; their
    /// action ids come back as [`DocumentTabsEvent::MenuAction`]. Without it
    /// a right click does nothing.
    pub fn with_context_menu(
        mut self,
        build: impl Fn(usize, &DocumentTab) -> Vec<MenuEntry> + 'static,
    ) -> Self {
        self.menu_builder = Some(Box::new(build));
        self
    }

    /// The strip's height (default [`DEFAULT_TAB_STRIP_HEIGHT`]).
    pub fn with_height(mut self, height: f64) -> Self {
        self.height = height.max(1.0);
        self
    }

    /// The title text size (default 13).
    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = size.max(1.0);
        self
    }

    /// Show the + button after the last tab (default on).
    pub fn with_new_button(mut self, on: bool) -> Self {
        self.new_button = on;
        self
    }

    /// The + button's tooltip (default "New tab").
    pub fn with_new_tab_tooltip(mut self, text: impl Into<String>) -> Self {
        self.new_tab_tooltip = text.into();
        self
    }

    pub fn with_margin(mut self, m: Insets) -> Self {
        self.base.margin = m;
        self
    }

    /// The tabs as of the last layout, left to right.
    pub fn tabs(&self) -> &[DocumentTab] {
        &self.tabs
    }

    /// The titles as drawn (elided to fit), left to right.
    pub fn titles(&self) -> Vec<String> {
        self.slots.iter().map(|s| s.title.clone()).collect()
    }

    /// How far the strip is scrolled sideways (0 = first tab at the left edge).
    pub fn scroll_x(&self) -> f64 {
        self.scroll_x
    }

    /// Whether a tab is lifted right now.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The strip-local rectangle of tab `index` where it is shown, if laid out.
    pub fn tab_rect(&self, index: usize) -> Option<Rect> {
        self.slots
            .get(index)
            .map(|s| Rect::new(s.shown_x - self.scroll_x, 0.0, s.w, self.bounds.height))
    }

    /// The strip-local rectangle of tab `index`'s close button.
    pub fn close_rect(&self, index: usize) -> Option<Rect> {
        self.tab_rect(index).map(|r| {
            Rect::new(
                r.x + r.width - GAP_BEFORE_CLOSE - CLOSE,
                (r.height - CLOSE) / 2.0,
                CLOSE,
                CLOSE,
            )
        })
    }

    /// The strip-local rectangle of the + button (empty when it is hidden).
    pub fn plus_rect(&self) -> Rect {
        if !self.new_button {
            return Rect::default();
        }
        Rect::new(self.tabs_w - self.scroll_x, 0.0, PLUS_W, self.bounds.height)
    }

    fn emit(&mut self, event: DocumentTabsEvent) {
        (self.handler)(event);
        crate::animation::request_layout();
        crate::animation::request_draw();
    }

    fn max_scroll(&self) -> f64 {
        (self.content_w - self.bounds.width).max(0.0)
    }

    fn set_scroll(&mut self, x: f64) {
        let x = x.clamp(0.0, self.max_scroll());
        if (x - self.scroll_x).abs() > f64::EPSILON {
            self.scroll_x = x;
            crate::animation::request_draw();
        }
    }

    fn measure(&self, text: &str) -> f64 {
        measure_text_metrics(&self.font, text, self.font_size).width
    }

    /// Lay the tabs out from the provider's current list, carrying each
    /// tab's shown position across by id so a reordered tab slides.
    fn rebuild_slots(&mut self) {
        let old: Vec<(u64, f64)> = self
            .tabs
            .iter()
            .zip(&self.slots)
            .map(|(t, s)| (t.id, s.shown_x))
            .collect();
        self.tabs = (self.provider)();
        let text_room_max = MAX_TAB_WIDTH - PAD_X - GAP_BEFORE_CLOSE * 2.0 - CLOSE;
        let mut x = 0.0;
        let mut slots = Vec::with_capacity(self.tabs.len());
        for tab in &self.tabs {
            let text_w = self.measure(&tab.title).min(text_room_max);
            let w = (PAD_X + text_w + GAP_BEFORE_CLOSE * 2.0 + CLOSE)
                .clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH);
            let room = w - PAD_X - GAP_BEFORE_CLOSE * 2.0 - CLOSE;
            let shown_x = old
                .iter()
                .find(|(id, _)| *id == tab.id)
                .map_or(x, |&(_, sx)| sx);
            slots.push(Slot {
                x,
                w,
                shown_x,
                title: elide(&self.font, self.font_size, &tab.title, room),
            });
            x += w;
        }
        self.slots = slots;
        self.tabs_w = x;
        self.content_w = x + if self.new_button { PLUS_W } else { 0.0 };
        self.refit_drag();
        let active = self.tabs.iter().find(|t| t.active).map(|t| t.id);
        if active != self.last_active {
            self.last_active = active;
            if let Some(slot) = active
                .and_then(|id| self.tabs.iter().position(|t| t.id == id))
                .and_then(|i| self.slots.get(i))
            {
                let (left, right) = (slot.x, slot.x + slot.w);
                if left < self.scroll_x {
                    self.scroll_x = left;
                } else if right > self.scroll_x + self.bounds.width && self.bounds.width > 0.0 {
                    self.scroll_x = right - self.bounds.width;
                }
            }
        }
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll());
    }

    /// Refresh the flags (dirty, active, …) from the provider at paint time
    /// when the tabs themselves are unchanged; a changed list waits for the
    /// next layout.
    fn refresh_flags(&mut self) {
        let fresh = (self.provider)();
        let same = fresh.len() == self.tabs.len()
            && fresh
                .iter()
                .zip(&self.tabs)
                .all(|(a, b)| a.id == b.id && a.title == b.title);
        if same {
            self.tabs = fresh;
        } else {
            crate::animation::request_layout();
        }
    }

    /// The tab under `pos`, and whether `pos` is on its close button.
    fn hit(&self, pos: Point) -> Option<(usize, bool)> {
        (0..self.slots.len()).find_map(|i| {
            let r = self.tab_rect(i)?;
            if !contains(r, pos) || r.x + r.width <= 0.0 {
                return None;
            }
            let on_close = self.close_rect(i).is_some_and(|c| contains(c, pos));
            Some((i, on_close))
        })
    }

    fn update_hover(&mut self, pos: Option<Point>) {
        let pos = pos.filter(|_| self.drag.is_none());
        let (hover, hover_close) = match pos.and_then(|p| self.hit(p)) {
            Some((i, c)) => (Some(i), c),
            None => (None, false),
        };
        let hover_plus = self.new_button && pos.is_some_and(|p| contains(self.plus_rect(), p));
        if hover != self.hover || hover_close != self.hover_close || hover_plus != self.hover_plus {
            self.hover = hover;
            self.hover_close = hover_close;
            self.hover_plus = hover_plus;
            self.tooltip = match (hover, hover_plus) {
                (Some(i), _) => self.tabs.get(i).map(|t| {
                    if t.tooltip.is_empty() {
                        t.title.clone()
                    } else {
                        t.tooltip.clone()
                    }
                }),
                (None, true) => Some(self.new_tab_tooltip.clone()),
                _ => None,
            };
            crate::animation::request_draw();
        }
    }

    fn on_wheel(&mut self, delta_x: f64, delta_y: f64) -> EventResult {
        let delta = if delta_x.abs() > delta_y.abs() {
            delta_x
        } else {
            -delta_y
        };
        if self.max_scroll() <= 0.0 {
            return EventResult::Ignored;
        }
        self.set_scroll(self.scroll_x + delta * WHEEL_STEP);
        EventResult::Consumed
    }
}

/// The surface a document sits on, which the active tab shares so the two
/// read as one: the deepest tone on a dark theme, the widget fill (white) on
/// a light one.
pub fn document_surface(v: &Visuals) -> Color {
    if v.is_dark() {
        v.bg_color
    } else {
        v.widget_bg
    }
}

/// `text` cut to fit `width` at `size`, ending in "…" when cut (one
/// character at a time, so it keeps as much as fits).
fn elide(font: &Font, size: f64, text: &str, width: f64) -> String {
    let measure = |s: &str| measure_text_metrics(font, s, size).width;
    if measure(text) <= width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        if measure(&candidate) <= width {
            return candidate;
        }
    }
    String::new()
}

/// Whether `p` falls inside `r` (edges included).
fn contains(r: Rect, p: Point) -> bool {
    p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height
}

impl Widget for DocumentTabs {
    crate::widgets::widget_as_any!();

    fn type_name(&self) -> &'static str {
        "DocumentTabs"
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
    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }

    fn layout(&mut self, available: Size) -> Size {
        self.bounds.width = available.width;
        self.bounds.height = self.height;
        self.rebuild_slots();
        self.step_edge_scroll();
        self.slide();
        Size::new(available.width, self.height)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        self.refresh_flags();
        self.paint_strip(ctx);
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        if self.menu.is_some() {
            return self.menu_event(event);
        }
        self.handle(event)
    }

    fn on_unconsumed_key(&mut self, key: &Key, modifiers: Modifiers) -> EventResult {
        self.unconsumed_key(key, modifiers)
    }

    fn has_active_modal(&self) -> bool {
        self.menu.as_ref().is_some_and(menu::TabMenu::is_open)
    }

    fn hit_test_global_overlay(&self, _local_pos: Point) -> bool {
        self.has_active_modal()
    }

    fn keeps_focus_on_press(&self) -> bool {
        true
    }

    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        let font = Arc::clone(&self.font);
        let size = self.font_size;
        if let Some(menu) = &mut self.menu {
            menu.paint(ctx, font, size);
        }
    }

    fn tooltip_text(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }

    fn tooltip_key(&self) -> Option<u64> {
        match (self.hover, self.hover_plus) {
            (Some(i), _) => Some(i as u64 + 1),
            (None, true) => Some(u64::MAX),
            _ => None,
        }
    }

    fn properties(&self) -> Vec<(&'static str, String)> {
        vec![
            ("tabs", self.tabs.len().to_string()),
            ("scroll_x", format!("{:.1}", self.scroll_x)),
            ("dragging", self.drag.is_some().to_string()),
        ]
    }
}

#[cfg(test)]
#[path = "document_tabs_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "document_tabs_drag_tests.rs"]
mod drag_tests;
