//! Laying out [`DocumentTabs`]: reading the provider, sizing each tab to its
//! title (elided to fit, measured in the face it is painted in), keeping the
//! scroll in range and the active tab in view, and bringing the drag, the
//! menu and the hover up to date with the tabs as they are now. The order
//! matters: the scroll settles before the lifted tab is placed against it,
//! and the hover is hit-tested last, against the final positions.

use crate::text::{measure_text_metrics, Font, FAUX_ITALIC_SHEAR};

use super::{
    DocumentTabs, Slot, CLOSE, GAP_BEFORE_CLOSE, MAX_TAB_WIDTH, MIN_TAB_WIDTH, PAD_X, PLUS_W,
};

/// The width of a tab's fixed parts: padding before the title, the gaps
/// around the close button and the button itself.
const CHROME_W: f64 = PAD_X + GAP_BEFORE_CLOSE * 2.0 + CLOSE;

impl DocumentTabs {
    /// Lay the tabs out from the provider's current list, carrying each
    /// tab's shown position across by id so a reordered tab slides.
    pub(super) fn rebuild_slots(&mut self) {
        let old: Vec<(u64, f64)> = self
            .tabs
            .iter()
            .zip(&self.slots)
            .map(|(t, s)| (t.id, s.shown_x))
            .collect();
        self.tabs = (self.provider)();
        let mut x = 0.0;
        let mut slots = Vec::with_capacity(self.tabs.len());
        for tab in &self.tabs {
            // A preview title is painted slanted: its advance is the same,
            // but the slant reaches past it by up to the shear of the size.
            let (font, slant) = if tab.preview {
                (&self.italic_font, FAUX_ITALIC_SHEAR * self.font_size)
            } else {
                (&self.font, 0.0)
            };
            let text_w = measure(font, self.font_size, &tab.title) + slant;
            let w = (CHROME_W + text_w).clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH);
            let room = w - CHROME_W - slant;
            let shown_x = old
                .iter()
                .find(|(id, _)| *id == tab.id)
                .map_or(x, |&(_, sx)| sx);
            slots.push(Slot {
                x,
                w,
                shown_x,
                title: elide(font, self.font_size, &tab.title, room),
            });
            x += w;
        }
        self.slots = slots;
        self.tabs_w = x;
        self.content_w = x + if self.new_button { PLUS_W } else { 0.0 };
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll());
        self.scroll_active_into_view();
        self.refit_drag();
        if let Some(id) = self.menu.as_ref().map(|m| m.tab_id()) {
            if !self.tabs.iter().any(|t| t.id == id) {
                self.close_menu();
            }
        }
        self.refresh_hover();
    }

    /// When the active tab changed, or moved to another index, scroll it
    /// into view.
    fn scroll_active_into_view(&mut self) {
        let active = self
            .tabs
            .iter()
            .position(|t| t.active)
            .map(|i| (self.tabs[i].id, i));
        if active == self.last_active {
            return;
        }
        self.last_active = active;
        let Some(slot) = active.and_then(|(_, i)| self.slots.get(i)) else {
            return;
        };
        let (left, right) = (slot.x, slot.x + slot.w);
        if left < self.scroll_x {
            self.scroll_x = left;
        } else if right > self.scroll_x + self.bounds.width && self.bounds.width > 0.0 {
            self.scroll_x = right - self.bounds.width;
        }
        self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll());
    }

    /// Refresh the flags (dirty, active, tooltip, …) from the provider at
    /// paint time when the tabs themselves are unchanged; a changed list
    /// waits for the next layout.
    pub(super) fn refresh_flags(&mut self) {
        let fresh = (self.provider)();
        let same = fresh.len() == self.tabs.len()
            && fresh
                .iter()
                .zip(&self.tabs)
                .all(|(a, b)| a.id == b.id && a.title == b.title && a.preview == b.preview);
        if same {
            self.tabs = fresh;
            self.refresh_hover();
        } else {
            crate::animation::request_layout();
        }
    }
}

/// Advance width of `text` at `size`.
fn measure(font: &Font, size: f64, text: &str) -> f64 {
    measure_text_metrics(font, text, size).width
}

/// `text` cut to fit `width` at `size`, ending in "…" when cut. It keeps
/// the longest prefix (on a character boundary) that fits with the "…",
/// found by binary search, so a long title costs O(log n) measurements.
pub(super) fn elide(font: &Font, size: f64, text: &str, width: f64) -> String {
    if measure(font, size, text) <= width {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let candidate = |keep: usize| format!("{}…", &text[..ends[keep]]);
    let fits = |keep: usize| measure(font, size, &candidate(keep)) <= width;
    if !fits(0) {
        return String::new();
    }
    // `fits(good)` holds and `fits(bad)` does not (`ends.len()` keeps the
    // whole text, which does not fit).
    let (mut good, mut bad) = (0, ends.len());
    while bad - good > 1 {
        let mid = good + (bad - good) / 2;
        if fits(mid) {
            good = mid;
        } else {
            bad = mid;
        }
    }
    candidate(good)
}
