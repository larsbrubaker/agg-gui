//! How a `Label`'s wrapped text is cut into lines: [`wrap_text`] at
//! whitespace alone, and, with [`Label::with_break_long_words`], through words
//! too wide for a line as well ([`broken_lines_with`]). `Label::layout` and
//! `measure_min_height` (in `label.rs`) both ask [`Label::wrap_lines`] at
//! [`Label::wrap_width`], so the height a parent is told is that of the lines
//! painted.

use std::borrow::Cow;
use std::sync::Arc;

use super::Label;
use crate::text::{broken_lines_with, with_pen_shaper, BreakLook, BreakOff, Font, TextShapeHints};

/// Break `text` into lines that each fit within `max_width` pixels at the given
/// font size.  Explicit `\n` characters always produce a new line.  Returns at
/// least one entry (possibly an empty string for blank text).  A line is
/// measured under the hints `hints_of` gives for it.
pub(crate) fn wrap_text(
    font: &Arc<Font>,
    text: &str,
    font_size: f64,
    max_width: f64,
    hints_of: impl Fn(&str) -> TextShapeHints,
) -> Vec<String> {
    use crate::text::measure_advance_with;
    let mut result = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            // Preserve explicit blank lines.
            result.push(String::new());
            continue;
        }
        let mut current: String = String::new();
        for word in paragraph.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
            } else {
                let candidate = format!("{current} {word}");
                let w = measure_advance_with(font, &candidate, font_size, &hints_of(&candidate));
                if w <= max_width {
                    current = candidate;
                } else {
                    result.push(std::mem::replace(&mut current, word.to_string()));
                }
            }
        }
        if !current.is_empty() {
            result.push(current);
        }
    }
    if result.is_empty() {
        result.push(String::new());
    }
    result
}

/// [`wrap_text`] that also breaks a word too wide for a line of its own, and
/// keeps the whitespace inside a line as it was written.
fn wrap_text_breaking_words(look: BreakLook<'_>, text: &str, max_width: f64) -> Vec<String> {
    let mut lines = Vec::new();
    with_pen_shaper(look.font, look.size, |shaper| {
        for paragraph in text.split('\n') {
            let paragraph = spaces_for_controls(paragraph.trim_end());
            if paragraph.is_empty() || shaper.surely_fits(&paragraph, max_width) {
                lines.push(paragraph.into_owned());
                continue;
            }
            let broken =
                broken_lines_with(shaper, look, &paragraph, max_width, BreakOff::EveryLine);
            lines.extend(
                broken
                    .iter()
                    .map(|l| paragraph[l.range.clone()].to_string()),
            );
        }
    });
    lines
}

/// `text` with a space for each whitespace character that fonts have no
/// glyph for (a tab, a carriage return), which would draw as a missing glyph.
fn spaces_for_controls(text: &str) -> Cow<'_, str> {
    let no_glyph =
        |c: char| c.is_whitespace() && (c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
    if text.contains(no_glyph) {
        Cow::Owned(text.replace(no_glyph, " "))
    } else {
        Cow::Borrowed(text)
    }
}

impl Label {
    /// Show words too wide for the label whole, for text such as commands,
    /// paths and addresses. A wrapped label ([`with_wrap`](Self::with_wrap),
    /// without which this does nothing) breaks lines only at whitespace, and
    /// a word wider than the label is cut off at its edge. With this on, such
    /// a word starts on a line of its own and goes on over as many lines as it
    /// needs, broken between characters. A word that fits a line is never
    /// broken, nor is what reads as one character (an accented letter, an
    /// emoji sequence) unless the label is narrower than that. Only a single
    /// character wider than the label still runs past its edge.
    ///
    /// Whitespace inside a line is shown as written, indentation included,
    /// with a space for each tab; without this option a run of it shows as
    /// one space. Whitespace where a line breaks is not drawn, as without it.
    ///
    /// # What does not show
    ///
    /// The label draws text, it does not spell it out:
    ///
    /// - Characters that draw nothing leave no trace: soft hyphens, zero-width
    ///   spaces and joiners, direction marks, variation selectors, tags.
    /// - Other spaces (a no-break space, a tab, an em space) look like a plain
    ///   one, or a little wider or narrower.
    /// - Spaces at the end of a line are not drawn.
    /// - A break inside a word looks like a break at a space or a newline.
    /// - A character that neither the font nor a fallback font has shows as the
    ///   missing-glyph shape. A font may have an empty one: every character it
    ///   lacks then shows as a gap.
    ///
    /// A program whose readers must tell these apart has to put something
    /// visible in their place before it sets the text.
    ///
    /// ```
    /// # use std::sync::Arc;
    /// # use agg_gui::{fonts::standard_ui_font, Label};
    /// let path = "C:/a/very/long/path/without/any/space/in/it.txt";
    /// let label = Label::new(path, Arc::new(standard_ui_font()))
    ///     .with_wrap(true)
    ///     .with_break_long_words(true);
    /// ```
    pub fn with_break_long_words(mut self, on: bool) -> Self {
        self.set_break_long_words(on);
        self
    }

    /// Setter form of [`with_break_long_words`](Self::with_break_long_words).
    pub fn set_break_long_words(&mut self, on: bool) {
        if self.break_long_words != on {
            self.break_long_words = on;
            self.forget_measurements();
        }
    }

    /// Whether words too wide for the label are broken
    /// ([`with_break_long_words`](Self::with_break_long_words)).
    pub fn breaks_long_words(&self) -> bool {
        self.break_long_words
    }

    /// Make the next layout measure and wrap again, and the next paint
    /// raster, after a setting changed how the text is cut or shaped.
    pub(super) fn forget_measurements(&mut self) {
        self.wrap_at_width = -1.0;
        self.layout_font_id = 0;
        self.cache.invalidate();
    }

    /// The width lines are cut to in a label given `available`. A line made
    /// to fit exactly must not lose its edge when the parent rounds the
    /// label's width down to a whole pixel.
    fn wrap_width(&self, available: f64) -> f64 {
        if self.break_long_words {
            crate::pixel_bounds::snap_extent(self.base.enforce_integer_bounds, available)
                .min(available)
        } else {
            available
        }
    }

    /// The label's text cut into lines for `available` width.
    pub(super) fn wrap_lines(&self, font: &Arc<Font>, size: f64, available: f64) -> Vec<String> {
        let width = self.wrap_width(available);
        if self.break_long_words {
            let look = BreakLook {
                font,
                size,
                left_to_right: self.left_to_right,
            };
            wrap_text_breaking_words(look, &self.text, width)
        } else {
            wrap_text(font, &self.text, size, width, |line| self.line_hints(line))
        }
    }

    /// How many lines the text takes at `available` width: those of the last
    /// layout when they were cut for it, so a parent that measures a very
    /// long text every frame does not have it cut again each time.
    pub(super) fn count_lines(&self, font: &Arc<Font>, size: f64, available: f64) -> usize {
        let laid_out = self.break_long_words
            && self.layout_text == self.text
            && self.layout_font_id == font.id()
            && self.layout_font_size == size
            && !self.wrap_is_stale(available);
        if laid_out {
            self.wrapped_lines.len()
        } else {
            self.wrap_lines(font, size, available).len()
        }
    }

    /// Whether lines cut for `self.wrap_at_width` no longer serve
    /// `available`. Lines that hold only whole words tolerate a pixel (a
    /// resize drag passes through many sub-pixel widths); lines filled to the
    /// edge do not, nor a change of the letter spacing they were filled at.
    pub(super) fn wrap_is_stale(&self, available: f64) -> bool {
        if self.break_long_words {
            self.wrap_at_width != available
                || self.wrap_interval != crate::font_settings::current_interval()
        } else {
            (self.wrap_at_width - available).abs() > 1.0
        }
    }
}
