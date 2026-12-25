//! `Hyperlink` — a clickable label rendered in link style (blue, underlined).
//!
//! Unlike a full URL-opening widget, `Hyperlink` fires a plain `on_click`
//! callback so callers can open URLs via whatever platform mechanism is
//! available (`web_sys::window().open()` on WASM, `open::open()` on native).
//! A click follows it, and so does Enter while it has the focus; Space does
//! not, as in browsers.

use std::sync::Arc;

use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole};
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, MouseButton};
use crate::geometry::{Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::text::{measure_text_metrics, Font};
use crate::widget::Widget;

// Colors are resolved from ctx.visuals() at paint time.

/// A text label that looks like a hyperlink (blue, underlined) and fires a
/// callback when clicked.
pub struct Hyperlink {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,

    text: String,
    font: Arc<Font>,
    font_size: f64,

    hovered: bool,
    on_click: Option<Box<dyn FnMut()>>,

    cache: crate::widget::BackbufferCache,
    last_sig: Option<(bool, u64, u64)>, // (hovered, w_bits, h_bits)
}

impl Hyperlink {
    pub fn new(text: impl Into<String>, font: Arc<Font>) -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            base: WidgetBase::new(),
            text: text.into(),
            font,
            font_size: crate::font_settings::default_font_size_or(14.0),
            hovered: false,
            on_click: None,
            cache: crate::widget::BackbufferCache::default(),
            last_sig: None,
        }
    }

    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }
    pub fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(cb));
        self
    }

    pub fn with_margin(mut self, m: Insets) -> Self {
        self.base.margin = m;
        self
    }
    pub fn with_h_anchor(mut self, h: HAnchor) -> Self {
        self.base.h_anchor = h;
        self
    }
    pub fn with_v_anchor(mut self, v: VAnchor) -> Self {
        self.base.v_anchor = v;
        self
    }
    pub fn with_min_size(mut self, s: Size) -> Self {
        self.base.min_size = s;
        self
    }
    pub fn with_max_size(mut self, s: Size) -> Self {
        self.base.max_size = s;
        self
    }

    /// Follow the link: a click, Enter, or a screen reader's request.
    fn follow(&mut self) {
        if let Some(cb) = self.on_click.as_mut() {
            cb();
        }
        // Click handler typically mutates app state.
        crate::animation::request_draw();
    }
}

impl Widget for Hyperlink {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "Hyperlink"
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

    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }
    fn min_size(&self) -> Size {
        self.base.min_size
    }
    fn max_size(&self) -> Size {
        self.base.max_size
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn backbuffer_cache_mut(&mut self) -> Option<&mut crate::widget::BackbufferCache> {
        Some(&mut self.cache)
    }

    /// Its text and font never change after construction, hover reaches it
    /// through event dispatch (and its layout signature), and the size, theme
    /// and typography epochs cover the rest, so an async-state change leaves
    /// its bitmap cached, unless a child was pushed into it (it would paint
    /// into that bitmap too).
    fn depends_on_async_state(&self) -> bool {
        !self.children.is_empty()
    }

    fn backbuffer_mode(&self) -> crate::widget::BackbufferMode {
        if crate::font_settings::lcd_enabled() {
            crate::widget::BackbufferMode::LcdCoverage
        } else {
            crate::widget::BackbufferMode::Rgba
        }
    }

    fn layout(&mut self, _available: Size) -> Size {
        let sig = (
            self.hovered,
            self.bounds.width.to_bits(),
            self.bounds.height.to_bits(),
        );
        if self.last_sig != Some(sig) {
            self.last_sig = Some(sig);
            self.cache.invalidate();
        }
        let h = self.font_size * 1.5;
        let w = measure_text_metrics(&self.font, &self.text, self.font_size).width;
        Size::new(w, h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        let color = if self.hovered {
            v.text_link_hovered
        } else {
            v.text_link
        };
        ctx.set_font(Arc::clone(&self.font));
        ctx.set_font_size(self.font_size);
        ctx.set_fill_color(color);

        let h = self.bounds.height;
        let m = ctx.measure_text(&self.text).unwrap_or_default();
        let ty = h * 0.5 - (m.ascent - m.descent) * 0.5;
        ctx.fill_text(&self.text, 0.0, ty);

        // Underline — drawn at the text baseline.
        let uw = m.width;
        let uy = ty - m.descent - 1.0; // 1 px below baseline
        ctx.set_stroke_color(color);
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.move_to(0.0, uy);
        ctx.line_to(uw, uy);
        ctx.stroke();
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseMove { pos } => {
                let was = self.hovered;
                self.hovered = self.hit_test(*pos);
                // Links show the pointing hand, as in browsers and egui.
                if self.hovered {
                    crate::cursor::set_cursor_icon(crate::cursor::CursorIcon::PointingHand);
                }
                if was != self.hovered {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => EventResult::Consumed,
            Event::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                if self.hit_test(*pos) {
                    self.follow();
                }
                EventResult::Consumed
            }
            Event::KeyDown {
                key: Key::Enter, ..
            } => {
                self.follow();
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }

    fn access_node(&self) -> Option<AccessNode> {
        Some(
            AccessNode::new(AccessRole::Link)
                .with_name(self.text.as_str())
                .with_action(AccessActionKind::Click),
        )
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        if *action != AccessAction::Click {
            return false;
        }
        self.follow();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Modifiers;
    use crate::App;
    use std::cell::Cell;
    use std::rc::Rc;

    const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");

    /// The link answers Tab, so the keyboard must be able to follow it: Enter
    /// does, as in a browser, and Space (which scrolls a page there) does not.
    #[test]
    fn enter_follows_the_focused_link_and_space_does_not() {
        let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
        let clicks = Rc::new(Cell::new(0));
        let count = Rc::clone(&clicks);
        let link = Hyperlink::new("egui", font).on_click(move || count.set(count.get() + 1));
        let mut app = App::new(Box::new(link));
        app.layout(Size::new(200.0, 40.0));
        app.on_key_down(Key::Tab, Modifiers::default());
        assert!(app.has_focus());
        app.on_key_down(Key::Char(' '), Modifiers::default());
        assert_eq!(clicks.get(), 0, "Space does not follow a link");
        app.on_key_down(Key::Enter, Modifiers::default());
        assert_eq!(clicks.get(), 1, "Enter follows the link");
    }
}
