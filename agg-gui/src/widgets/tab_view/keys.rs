//! The bar of a [`TabView`](super::TabView) under the keyboard: which part of
//! it has the keys, what each key does there, and the ring round that part.
//!
//! The view is one stop of the Tab key, before the widgets of its page. Its
//! keys are on the tabs, which means on the tab on show, for moving on shows
//! the page at once; or on the action button, which Tab reaches from the tabs.
//! They start on the tabs whenever the view gets the focus, also when
//! Shift+Tab brings it back from the page: the view is not told which way the
//! focus came. A view the app rebuilds is a new one that gets the focus, so its
//! keys start on the tabs too, even when the old one's were on the button.
//!
//! The tabs leave Enter and Space to a dialog's default action or the app, and
//! Up and Down, which are no direction of a bar that lies flat, to the app. No
//! key held with a modifier is taken, so that an app's shortcuts work.
//!
//! What a widget in the page or the sidebar ignores bubbles to the view, the
//! news of its focus and its keys included, and must not be taken for the
//! view's own. The `App` marks the widget it gives the focus with a fresh
//! [`FocusStamp`] before it says so: the focus is the view's when its own stamp
//! is a new one. News that a widget in the view takes never bubbles, so the view
//! also looks at it on its way down. A popup open in the page is sent the keys
//! while the focus stays on the bar, so meanwhile they are not the bar's either.

use super::{TabView, ACTION_BTN_W};
use crate::draw_ctx::DrawCtx;
use crate::event::{EventResult, Key, Modifiers};
use crate::focus::FocusStamp;
use crate::geometry::Rect;
use crate::widget::active_modal_path;
use crate::widgets::button::ButtonTheme;

/// What the view knows of its focus.
#[derive(Default)]
pub(super) struct BarFocus {
    /// The view itself has the focus, not a widget in it.
    focused: bool,
    /// The keys were moved on to the action button. Only while `focused`; see
    /// [`TabView::bar_part`] for where they are.
    on_action: bool,
    /// The stamp the view had when it last got the focus.
    told: FocusStamp,
}

/// A part of the bar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BarPart {
    Tab(usize),
    Action,
}

impl TabView {
    /// The part of the bar that has the keys while the view has the focus, and
    /// gets them with it otherwise; `None` for an empty bar.
    pub(super) fn bar_part(&self) -> Option<BarPart> {
        let tabs = !self.tab_labels.is_empty();
        match self.action_label.is_some() {
            true if self.bar.on_action || !tabs => Some(BarPart::Action),
            _ => tabs.then_some(BarPart::Tab(self.active_tab)),
        }
    }

    /// Where `part` is drawn.
    pub(super) fn part_rect(&self, part: BarPart) -> Rect {
        let (y, height) = (self.content_height(), self.bar_height());
        match part {
            BarPart::Tab(i) => {
                let width = self.tabs_width() / self.tab_labels.len().max(1) as f64;
                Rect::new(i as f64 * width, y, width, height)
            }
            BarPart::Action => Rect::new(self.tabs_width(), y, ACTION_BTN_W, height),
        }
    }

    /// Put the keys on the action button or back on the tabs.
    pub(super) fn move_keys(&mut self, on_action: bool) {
        self.bar.on_action = on_action;
        crate::animation::request_draw();
    }

    /// A widget in the view is about to hear that it got the focus. The view
    /// has mostly heard that it lost its own, but not when the app took it out
    /// of the tree with the focus and put it back later: nobody tells a widget
    /// that is not there.
    pub(super) fn focus_goes_below(&mut self) {
        self.focus_lost();
    }

    /// The view, or a widget in it that ignored the news, got the focus. Only
    /// the stamp tells these two apart here: that the news went by on its way
    /// down can't be noted for now, since a widget that takes it leaves the note
    /// standing for the view's own next focus.
    pub(super) fn focus_gained(&mut self) -> EventResult {
        self.bar.focused = self.base.focus_stamp != self.bar.told;
        self.bar.on_action = false;
        if !self.bar.focused {
            return EventResult::Ignored;
        }
        self.bar.told = self.base.focus_stamp.duplicate();
        crate::animation::request_draw();
        EventResult::Consumed
    }

    /// The view, or a widget in it that ignored the news, lost the focus.
    pub(super) fn focus_lost(&mut self) -> EventResult {
        self.bar.on_action = false;
        if !std::mem::take(&mut self.bar.focused) {
            return EventResult::Ignored;
        }
        crate::animation::request_draw();
        EventResult::Consumed
    }

    pub(super) fn bar_key(&mut self, key: &Key, mods: Modifiers) -> EventResult {
        if !self.bar.focused || mods.ctrl || mods.alt || mods.meta {
            return EventResult::Ignored;
        }
        // A popup in the page: the key was sent to it.
        let mut children = self.children.iter();
        if children.any(|child| active_modal_path(child.as_ref()).is_some()) {
            return EventResult::Ignored;
        }
        match (self.bar_part(), key, mods.shift) {
            (Some(BarPart::Tab(_)), Key::Tab, false) if self.action_label.is_some() => {
                self.move_keys(true);
            }
            // On to the next widget. When there is none the focus stays here and
            // the view hears of no change, so the round starts anew now.
            (Some(BarPart::Action), Key::Tab, false) => {
                self.move_keys(false);
                return EventResult::Ignored;
            }
            (Some(BarPart::Action), Key::Tab, true) if !self.tab_labels.is_empty() => {
                self.move_keys(false);
            }
            (Some(BarPart::Action), Key::Enter | Key::Char(' '), false) => self.press_action(),
            (Some(BarPart::Tab(at)), _, false) => return self.tabs_key(at, key),
            _ => return EventResult::Ignored,
        }
        EventResult::Consumed
    }

    /// `key` on the tabs, with the one at `at` on show. At an end the key is
    /// taken all the same, so that it does not scroll what is around the view.
    fn tabs_key(&mut self, at: usize, key: &Key) -> EventResult {
        let last = self.tab_labels.len().saturating_sub(1);
        let to = match key {
            Key::ArrowLeft => at.saturating_sub(1),
            Key::ArrowRight => (at + 1).min(last),
            Key::Home => 0,
            Key::End => last,
            _ => return EventResult::Ignored,
        };
        if to != at {
            self.press_tab(to);
            crate::animation::request_draw();
        }
        EventResult::Consumed
    }

    /// The ring round the part that has the keys, just inside it as a
    /// [`Button`](crate::widgets::Button)'s is, and only for a focus the
    /// keyboard gave.
    pub(super) fn paint_ring(&self, ctx: &mut dyn DrawCtx) {
        if !self.bar.focused || !self.base.focus_visible {
            return;
        }
        let Some(part) = self.bar_part() else {
            return;
        };
        let at = self.part_rect(part);
        let theme = ButtonTheme::default();
        let (ring, inset) = (theme.focus_ring_width, theme.focus_ring_width * 0.5);
        ctx.set_stroke_color(ctx.visuals().accent_focus);
        ctx.set_line_width(ring);
        ctx.begin_path();
        ctx.rounded_rect(
            at.x + inset,
            at.y + inset,
            (at.width - ring).max(0.0),
            (at.height - ring).max(0.0),
            (theme.border_radius - inset).max(0.0),
        );
        ctx.stroke();
    }
}
