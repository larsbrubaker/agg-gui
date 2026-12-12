//! A test harness for the incremental word wrap (`wrap_cache.rs`) outside a
//! widget: [`TestWrap`] keeps a [`WrapCache`] with the text it last wrapped
//! and an edit journal (`edit_journal.rs`), and tells the wrap each new text
//! as the undo history would tell it the area's edits: by the bytes that
//! changed (found here by comparing the texts) with the text they replaced,
//! under a new content epoch. The rows it made are read back as owned
//! [`WrappedLine`]s, to compare with a whole wrap
//! ([`wrap_text_indexed`](super::wrap::wrap_text_indexed)), after every line
//! not wrapped yet is wrapped as a view scrolled over it would wrap it
//! (`lazy_wrap.rs`).

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::Arc;

use super::edit_journal::EditJournal;
use super::line_index::LineSplice;
use super::rows::Rows;
use super::text_edit::diff;
use super::wrap::WrappedLine;
use super::wrap_cache::{WrapCache, WrapSource, WrapUpdate};
use crate::text::Font;

/// See the module header.
#[derive(Default)]
pub(super) struct TestWrap {
    cache: WrapCache,
    journal: EditJournal,
    text: Rc<RefCell<String>>,
    epoch: u64,
    /// The font of the last update, for the lines wrapped when read.
    font: Option<Arc<Font>>,
}

impl Deref for TestWrap {
    type Target = WrapCache;
    fn deref(&self) -> &WrapCache {
        &self.cache
    }
}

impl DerefMut for TestWrap {
    fn deref_mut(&mut self) -> &mut WrapCache {
        &mut self.cache
    }
}

impl TestWrap {
    /// Wrap `text`, reached from the text of the last update by the edit
    /// that changed its bytes (none the first time).
    pub(super) fn update(
        &mut self,
        font: &Arc<Font>,
        text: &str,
        font_size: f64,
        max_width: f64,
    ) -> (WrapUpdate, Option<LineSplice>) {
        let old = self.text.replace(text.to_string());
        if let Some(edit) = diff(&old, text) {
            let span = (edit.at, edit.removed.len(), edit.inserted.len());
            self.journal
                .push(self.epoch, self.epoch + 1, vec![span], Some(&edit.removed));
            self.epoch += 1;
        }
        let source = WrapSource {
            text,
            buffer: 1,
            epoch: self.epoch,
            journal: Some(&self.journal),
        };
        self.font = Some(Arc::clone(font));
        self.cache.update(font, &source, font_size, max_width)
    }

    /// Wrap `text`, told it was reached from the text of the last update by
    /// `spans` applied in order (`removed` the text a lone span took out),
    /// true or not: a journal entry the text does not bear out must still
    /// leave the rows a whole wrap makes.
    pub(super) fn update_by_spans(
        &mut self,
        font: &Arc<Font>,
        text: &str,
        spans: Vec<(usize, usize, usize)>,
        removed: Option<&str>,
        size_and_width: (f64, f64),
    ) -> (WrapUpdate, Option<LineSplice>) {
        self.text.replace(text.to_string());
        self.journal
            .push(self.epoch, self.epoch + 1, spans, removed);
        self.epoch += 1;
        let source = WrapSource {
            text,
            buffer: 1,
            epoch: self.epoch,
            journal: Some(&self.journal),
        };
        self.font = Some(Arc::clone(font));
        self.cache
            .update(font, &source, size_and_width.0, size_and_width.1)
    }

    /// Wrap every line not wrapped yet, as scrolling over the whole text
    /// would (`lazy_wrap.rs`); returns how many lines that wrapped.
    pub(super) fn wrap_everything(&mut self) -> usize {
        let Some(font) = self.font.clone() else {
            return 0;
        };
        let text = self.text.borrow();
        self.cache
            .resolve_lines(&font, &text, self.epoch, 0..usize::MAX)
            .lines
    }

    /// The rows as owned values, every line wrapped first
    /// ([`wrap_everything`](Self::wrap_everything)).
    pub(super) fn rows(&mut self) -> Vec<WrappedLine> {
        self.wrap_everything();
        let text = self.text.borrow();
        let rows = Rows::new(
            self.cache.index(),
            std::cell::Ref::map(text, String::as_str),
        );
        rows.iter_from(0)
            .map(|r| WrappedLine {
                start: r.start,
                end: r.end,
                text: r.text.to_string(),
                hard_break: rows.ends_line_at_newline(&r),
                pens: Default::default(),
            })
            .collect()
    }
}
