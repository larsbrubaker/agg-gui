//! Which way a `Label`'s lines run. A line is shaped in one direction, that of
//! its first letter; with [`Label::with_left_to_right`] every line runs left to
//! right, under the hints of
//! [`TextShapeHints::left_to_right`](crate::text::TextShapeHints::left_to_right).
//! Every measure and drawing of a line goes through [`Label::line_hints`], or
//! [`measure_line`] and [`draw_line`] with its result, so the wrap, the bounds,
//! the ellipsis and the paint agree on its width.

use super::Label;
use crate::draw_ctx::DrawCtx;
use crate::text::{TextMetrics, TextShapeHints};

impl Label {
    /// Lay every line out left to right whatever it starts with, for text
    /// whose characters must be seen in the order they are written, such as
    /// commands, paths and addresses. Without this a line whose first letter
    /// is Hebrew or Arabic runs right to left as a whole, so the Latin words
    /// and digits in it are drawn backwards.
    ///
    /// Lines that run left to right anyway are drawn as they are without it.
    /// Right-to-left letters are drawn in written order as well, first letter
    /// leftmost, as they already are in a line that starts with a Latin one
    /// ([`TextShapeHints::left_to_right`]). The alignment
    /// ([`with_align`](Self::with_align)) is not affected.
    ///
    /// Direction marks and overrides in the text turn nothing and draw
    /// nothing. They are among the characters a label does not show, listed
    /// at [`with_break_long_words`](Self::with_break_long_words).
    ///
    /// ```
    /// # use std::sync::Arc;
    /// # use agg_gui::{fonts::standard_ui_font, Label};
    /// let label = Label::new("\u{5D0}.txt /srv/data", Arc::new(standard_ui_font()))
    ///     .with_left_to_right(true);
    /// ```
    pub fn with_left_to_right(mut self, on: bool) -> Self {
        self.set_left_to_right(on);
        self
    }

    /// Setter form of [`with_left_to_right`](Self::with_left_to_right).
    pub fn set_left_to_right(&mut self, on: bool) {
        if self.left_to_right != on {
            self.left_to_right = on;
            self.forget_measurements();
        }
    }

    /// Whether every line runs left to right
    /// ([`with_left_to_right`](Self::with_left_to_right)).
    pub fn is_left_to_right(&self) -> bool {
        self.left_to_right
    }

    /// The hints `line` is measured and drawn with: the default ones, which
    /// leave it to the text, unless the label is left to right.
    pub(super) fn line_hints(&self, line: &str) -> TextShapeHints {
        if self.left_to_right {
            TextShapeHints::left_to_right(line)
        } else {
            TextShapeHints::default()
        }
    }
}

/// `ctx`'s measure of `line` under `hints`.
pub(super) fn measure_line(
    ctx: &dyn DrawCtx,
    line: &str,
    hints: &TextShapeHints,
) -> Option<TextMetrics> {
    if hints.is_default() {
        ctx.measure_text(line)
    } else {
        ctx.measure_text_with(line, hints)
    }
}

/// Draw `line` under `hints` from the baseline origin `(x, y)`.
pub(crate) fn draw_line(ctx: &mut dyn DrawCtx, line: &str, x: f64, y: f64, hints: &TextShapeHints) {
    if hints.is_default() {
        ctx.fill_text(line, x, y);
    } else {
        ctx.fill_text_with(line, x, y, hints);
    }
}
