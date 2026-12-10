//! Carrying a [`TextArea`](super::TextArea)'s wrap and highlighting over to
//! the next area built on the same [`TextAreaHistory`](super::TextAreaHistory).
//!
//! An app that rebuilds its editor (Notewell does on every zoom step, wrap
//! toggle and theme change) would otherwise wrap and highlight the whole text
//! again in the new area's first frame: with the scroll position restored at
//! the end of a 100k-line file, that is every line. So a dropped area parks
//! its wrapped rows, its line index (`wrap_cache.rs`) and its stateful
//! highlighter's cache (`highlight_cache.rs`) on its history handle, and the
//! next area takes them at its first wrap. Nothing is trusted blindly: the
//! line index diffs the parked text against the buffer as after any edit, a
//! new width or font wraps again from scratch, and the highlighting is taken
//! over only by a highlighter of the same type at the same
//! [`revision`](super::StatefulHighlighter::revision) (a theme change still
//! drops it through the visuals epoch).
//!
//! Only one area holds the layout at a time: two areas shown at once on one
//! handle each build their own, and the one dropped last parks.

use super::highlight_cache::HighlightEngine;
use super::wrap::WrappedLine;
use super::wrap_cache::WrapCache;
use super::TextArea;

/// What a dropped area leaves on its history handle.
pub(super) struct ParkedLayout {
    wrap: WrapCache,
    rows: Vec<WrappedLine>,
    engine: Option<Box<dyn HighlightEngine>>,
}

impl TextArea {
    /// At the area's first wrap, take over the layout the last area dropped
    /// on its history handle, if any (see the module header).
    pub(super) fn adopt_parked_layout(&mut self) {
        if self.parked_checked {
            return;
        }
        self.parked_checked = true;
        if !self.cached_lines.is_empty() {
            return;
        }
        let Some(parked) = self.history.take_parked() else {
            return;
        };
        self.wrap_cache = parked.wrap;
        self.cached_lines = parked.rows;
        if let (Some(engine), Some(old)) = (self.stateful.as_mut(), parked.engine) {
            engine.adopt(old);
        }
    }
}

impl Drop for TextArea {
    /// Park the wrap and highlighting on the history handle for the next
    /// area built on it (see the module header).
    fn drop(&mut self) {
        if self.cached_lines.is_empty() {
            return;
        }
        self.history.park(ParkedLayout {
            wrap: std::mem::take(&mut self.wrap_cache),
            rows: std::mem::take(&mut self.cached_lines),
            engine: self.stateful.take(),
        });
    }
}
