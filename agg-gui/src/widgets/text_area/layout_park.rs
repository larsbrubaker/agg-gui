//! Carrying a [`TextArea`](super::TextArea)'s wrap and highlighting over to
//! the next area built on the same [`TextAreaHistory`](super::TextAreaHistory).
//!
//! An app that rebuilds its editor (Notewell does on every zoom step, wrap
//! toggle and theme change) would otherwise wrap and highlight the whole text
//! again in the new area's first frame: with the scroll position restored at
//! the end of a 100k-line file, that is every line. So a dropped area parks
//! its wrapped rows, its line index (`wrap_cache.rs`) and its stateful
//! highlighter's cache (`highlight_cache.rs`) for its history handle, and the
//! next area built on that handle takes them at its first wrap. Nothing is trusted blindly: the
//! line index diffs the parked text against the buffer as after any edit, a
//! new width or font wraps again from scratch, and the highlighting is taken
//! over only by a highlighter of the same type at the same
//! [`revision`](super::StatefulHighlighter::revision) (a theme change still
//! drops it through the visuals epoch).
//!
//! Only one area holds the layout at a time: two areas shown at once on one
//! handle each build their own, and the one dropped last parks.
//!
//! A parked layout holds a copy of the text, a string per row and the
//! highlighting, so an app with many documents open (a tab each, every one
//! with its own history) would keep all of that for every tab it ever showed.
//! The layouts are therefore parked in one list per thread rather than on the
//! handles, holding only the [`PARKED_HISTORIES`] most recently parked: the
//! tabs switched between most stay fast, and the rest build their layout
//! again when shown. A layout is dropped with its history, too.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Weak;

use super::highlight_cache::HighlightEngine;
use super::history::HistoryInner;
use super::wrap::WrappedLine;
use super::wrap_cache::WrapCache;
use super::{TextArea, TextAreaHistory};

/// How many histories' layouts stay parked (see the module header).
pub(super) const PARKED_HISTORIES: usize = 4;

thread_local! {
    /// The parked layouts, least recently parked first.
    static PARKED: RefCell<VecDeque<(Weak<RefCell<HistoryInner>>, ParkedLayout)>> =
        const { RefCell::new(VecDeque::new()) };
}

/// Park `layout` for the next area built on `history`, evicting the layouts
/// of histories that are gone and the least recently parked beyond
/// [`PARKED_HISTORIES`].
fn park(history: &TextAreaHistory, layout: ParkedLayout) {
    // Evicted layouts are dropped after the list is released.
    let evicted: Vec<_> = PARKED.with(|parked| {
        let mut parked = parked.borrow_mut();
        let mut evicted = Vec::new();
        let mut kept = VecDeque::with_capacity(PARKED_HISTORIES + 1);
        for entry in parked.drain(..) {
            if entry.0.strong_count() == 0 || history.is(&entry.0) {
                evicted.push(entry);
            } else {
                kept.push_back(entry);
            }
        }
        kept.push_back((history.downgrade(), layout));
        while kept.len() > PARKED_HISTORIES {
            evicted.extend(kept.pop_front());
        }
        *parked = kept;
        evicted
    });
    drop(evicted);
}

/// Drop the layouts of histories that are gone; a history calls it as it is
/// dropped, so its layout goes with it.
pub(super) fn forget_dropped_histories() {
    let gone: Vec<_> = PARKED
        .try_with(|parked| {
            let Ok(mut parked) = parked.try_borrow_mut() else {
                return Vec::new();
            };
            let (kept, gone) = parked.drain(..).partition(|(h, _)| h.strong_count() > 0);
            *parked = kept;
            gone.into_iter().collect()
        })
        .unwrap_or_default();
    drop(gone);
}

/// Take the layout parked for `history`, if it is still parked.
fn take_parked(history: &TextAreaHistory) -> Option<ParkedLayout> {
    PARKED.with(|parked| {
        let mut parked = parked.borrow_mut();
        let at = parked.iter().position(|(h, _)| history.is(h))?;
        parked.remove(at).map(|(_, layout)| layout)
    })
}

/// Whether a layout is parked for `history` (tests).
#[cfg(test)]
pub(super) fn is_parked(history: &TextAreaHistory) -> bool {
    PARKED.with(|parked| parked.borrow().iter().any(|(h, _)| history.is(h)))
}

/// How many layouts are parked on this thread (tests).
#[cfg(test)]
pub(super) fn parked_count() -> usize {
    PARKED.with(|parked| parked.borrow().len())
}

/// What a dropped area leaves for its history handle.
pub(super) struct ParkedLayout {
    wrap: WrapCache,
    rows: Vec<WrappedLine>,
    engine: Option<Box<dyn HighlightEngine>>,
}

impl TextArea {
    /// At the area's first wrap, take over the layout the last area dropped
    /// on its history handle, if any (see the module header). Returns whether
    /// it did: the rows are then new to this area, so whatever it publishes
    /// about them (its scroll watch's row map) must be published even when
    /// the wrap leaves them unchanged.
    pub(super) fn adopt_parked_layout(&mut self) -> bool {
        if self.parked_checked {
            return false;
        }
        self.parked_checked = true;
        if !self.cached_lines.is_empty() {
            return false;
        }
        let Some(parked) = take_parked(&self.history) else {
            return false;
        };
        self.wrap_cache = parked.wrap;
        self.cached_lines = parked.rows;
        if let (Some(engine), Some(old)) = (self.stateful.as_mut(), parked.engine) {
            engine.adopt(old);
        }
        true
    }
}

impl Drop for TextArea {
    /// Park the wrap and highlighting on the history handle for the next
    /// area built on it (see the module header).
    fn drop(&mut self) {
        if self.cached_lines.is_empty() {
            return;
        }
        park(
            &self.history,
            ParkedLayout {
                wrap: std::mem::take(&mut self.wrap_cache),
                rows: std::mem::take(&mut self.cached_lines),
                engine: self.stateful.take(),
            },
        );
    }
}
