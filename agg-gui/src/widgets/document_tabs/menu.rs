//! The context menu [`DocumentTabs`] hosts for the app: the entries come
//! from [`DocumentTabs::with_context_menu`], the chosen action goes back as
//! [`DocumentTabsEvent::MenuAction`].
//!
//! It is a [`PopupMenu`] hosted the way `menu/widget/popup_local.rs`
//! describes: opened at a strip-local point, events forwarded in strip
//! coordinates, painted from the strip's global overlay, and modal while
//! open (the strip answers `has_active_modal`), so a press outside closes it
//! without reaching the widget beneath. The menu remembers its tab by id and
//! looks the index up again when an action is chosen.

use std::sync::Arc;

use crate::access::{AccessAction, AccessNode, AccessRole};
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::Point;
use crate::text::Font;
use crate::widget::current_viewport;
use crate::widgets::menu::{MenuResponse, PopupMenu};

use super::{DocumentTabs, DocumentTabsEvent};

/// An open tab menu.
pub(super) struct TabMenu {
    menu: PopupMenu,
    id: u64,
}

impl TabMenu {
    /// The id of the tab the menu is for.
    pub(super) fn tab_id(&self) -> u64 {
        self.id
    }

    pub(super) fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Record the strip's position for the menu (from the strip's `paint`).
    pub(super) fn sync_root_origin(&mut self, ctx: &dyn DrawCtx) {
        self.menu.sync_root_origin(ctx);
    }

    /// Paint the menu (from the strip's `paint_global_overlay`).
    pub(super) fn paint(&mut self, ctx: &mut dyn DrawCtx, font: Arc<Font>, size: f64) {
        if self.menu.is_open() {
            self.menu.paint_local(ctx, font, size, current_viewport());
        }
    }
}

impl DocumentTabs {
    /// Open the app's menu for tab `index` at strip-local `pos`; false when
    /// the app gave no menu (or an empty one).
    pub(super) fn open_menu(&mut self, index: usize, pos: Point) -> bool {
        let (Some(build), Some(tab)) = (self.menu_builder.as_ref(), self.tabs.get(index)) else {
            return false;
        };
        let entries = build(index, tab);
        if entries.is_empty() {
            return false;
        }
        let mut menu = PopupMenu::new(entries);
        menu.open_at_local(pos);
        self.menu = Some(TabMenu { menu, id: tab.id });
        self.forget_hover();
        crate::animation::request_draw();
        true
    }

    /// A strip-local event while the menu is open: route it to the menu and
    /// send a chosen action to the app.
    pub(super) fn menu_event(&mut self, event: &Event) -> EventResult {
        let Some(open) = self.menu.as_mut() else {
            return EventResult::Ignored;
        };
        if matches!(event, Event::MouseUp { .. }) && open.menu.take_suppress_mouse_up() {
            if !open.menu.is_open() {
                self.close_menu();
            }
            return EventResult::Consumed;
        }
        let (result, response) = open.menu.handle_local_event(event, current_viewport());
        match response {
            MenuResponse::None => {
                if !open.menu.is_open() {
                    self.close_menu();
                }
                result
            }
            _ => {
                self.run_menu_response(response);
                EventResult::Consumed
            }
        }
    }

    /// Close the menu once a row was chosen or it was dismissed, and send a
    /// chosen action to the app.
    fn run_menu_response(&mut self, response: MenuResponse) {
        let Some(id) = self.menu.as_ref().map(TabMenu::tab_id) else {
            return;
        };
        match response {
            MenuResponse::Action(action) => {
                self.close_menu();
                // The tabs may have changed while the menu was open.
                let index = (self.provider)().iter().position(|t| t.id == id);
                if let Some(index) = index {
                    self.emit(DocumentTabsEvent::MenuAction { index, id, action });
                }
            }
            MenuResponse::Closed => self.close_menu(),
            MenuResponse::None => {}
        }
    }

    /// The strip for a screen reader, holding the open menu
    /// (`menu/widget/popup_access.rs`); the tabs themselves are not described.
    pub(super) fn menu_access_node(&self) -> AccessNode {
        let role = AccessRole::Group;
        match &self.menu {
            Some(open) => open.menu.host_access_node(role, current_viewport()),
            None => AccessNode::new(role),
        }
    }

    /// Do a screen reader's `action` on the open menu's row `part`.
    pub(super) fn menu_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let response = self.menu.as_mut().and_then(|open| {
            open.menu
                .perform_access_action(action, part, current_viewport())
        });
        let done = response.is_some();
        self.run_menu_response(response.unwrap_or(MenuResponse::None));
        done
    }

    /// Close the menu (its tab went away, or it finished).
    pub(super) fn close_menu(&mut self) {
        self.menu = None;
        crate::animation::request_draw();
    }
}
