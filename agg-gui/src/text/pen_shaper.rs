//! [`PenShaper`]: measures many texts in one font and size from one parse of
//! the font, for the `TextArea` word wrap (`widgets/text_area/wrap.rs`).
//!
//! Shaping a text with [`shape_glyphs`](super::shape_glyphs) parses the font's
//! tables into a `rustybuzz::Face` first, which costs more than shaping a short
//! line, and puts the result in the bounded shape cache (`shape_cache.rs`). A
//! wrap of a large file shapes every source line once, so it borrows one face
//! for the whole pass ([`with_pen_shaper`]) and keeps its lines out of the
//! cache, where they would evict the UI's labels.
//!
//! Even so, shaping costs tens of microseconds a line in a code font with
//! many contextual alternates, seconds for a 100k-line file. Most source lines
//! are far shorter than the wrap width, which [`PenShaper::surely_fits`]
//! proves without shaping: for a font whose positioning only places marks (no
//! `kern` table, no GPOS lookups but mark attachment) each glyph advances by at
//! most the widest advance in its `hmtx` (any substitute is a glyph of the
//! font too), so `n` ASCII characters, which shape to at most `n` glyphs,
//! span at most `n` times that plus the letter-spacing interval. Fonts with
//! kerning or other positioning, and lines with any other character, are
//! shaped.

use ttf_parser::gpos::PositioningSubtable;

use super::shape_cache::{clustered_glyphs, shaping_features};
use super::Font;

/// Measures texts from one parsed face; made by [`with_pen_shaper`].
pub(crate) struct PenShaper<'a> {
    font: &'a Font,
    face: &'a rustybuzz::Face<'a>,
    size: f64,
    interval_px: f64,
    /// The most one ASCII character can advance the pen, interval included,
    /// when the font stack allows the bound (see the module header).
    ascii_advance_bound: Option<f64>,
}

/// Run `f` with a [`PenShaper`] for `font` at `size` px.
pub(crate) fn with_pen_shaper<R>(font: &Font, size: f64, f: impl FnOnce(&mut PenShaper) -> R) -> R {
    let interval_px = crate::font_settings::current_interval() * size;
    font.with_rb_face(|face| {
        f(&mut PenShaper {
            font,
            face,
            size,
            interval_px,
            ascii_advance_bound: advance_bound(font, face, size)
                .map(|a| (a + interval_px).max(0.0)),
        })
    })
}

/// The widest glyph advance in px of `font` (parsed as `face`) and its
/// fallbacks at `size`, or `None` when the primary font positions anything
/// but marks, so a glyph can move further than its advance.
fn advance_bound(font: &Font, face: &rustybuzz::Face<'_>, size: f64) -> Option<f64> {
    if face.tables().kern.is_some() {
        return None;
    }
    if let Some(gpos) = face.tables().gpos {
        for lookup in gpos.lookups {
            let marks_only = lookup
                .subtables
                .into_iter::<PositioningSubtable>()
                .all(|sub| {
                    matches!(
                        sub,
                        PositioningSubtable::MarkToBase(_)
                            | PositioningSubtable::MarkToLigature(_)
                            | PositioningSubtable::MarkToMark(_)
                    )
                });
            if !marks_only {
                return None;
            }
        }
    }
    let widest = |f: &ttf_parser::Face<'_>, upem: f64| {
        (0..f.number_of_glyphs())
            .filter_map(|g| f.glyph_hor_advance(ttf_parser::GlyphId(g)))
            .max()
            .map_or(0.0, |a| a as f64 * size / upem)
    };
    let mut bound = widest(face, font.units_per_em() as f64);
    let mut fallback = font.fallback.as_ref();
    while let Some(fb) = fallback {
        bound = bound.max(fb.with_ttf_face(|f| widest(f, fb.units_per_em() as f64)));
        fallback = fb.fallback.as_ref();
    }
    Some(bound)
}

impl PenShaper<'_> {
    /// Whether `text` is certainly no wider than `max_width` without shaping
    /// it (see the module header); `false` means "shape it to find out".
    pub(crate) fn surely_fits(&self, text: &str, max_width: f64) -> bool {
        self.ascii_advance_bound
            .is_some_and(|per_char| text.is_ascii() && text.len() as f64 * per_char <= max_width)
    }

    /// The pen position at every byte boundary of `text` from ONE shaping of
    /// the whole text: `x[b]` is the summed advance (with the letter-spacing
    /// interval, as [`measure_advance`](super::measure_advance) adds it) of
    /// every glyph whose cluster starts before byte `b`, so `x[e] - x[s]` is
    /// the width of `text[s..e]` without shaping that slice again. Kerning and
    /// contextual forms across `s` are those of the whole text, which is what
    /// the text looks like where it sits in the line. `x` is reused as the
    /// output buffer.
    pub(crate) fn pen_positions(&mut self, text: &str, x: &mut Vec<f64>) {
        x.clear();
        x.resize(text.len() + 1, 0.0);
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        let output = rustybuzz::shape(self.face, shaping_features(self.font), buffer);
        let glyphs = clustered_glyphs(self.font, text, self.size, &output);
        for (cluster, glyph) in glyphs {
            // Advances land on the cluster's start byte, summed below.
            if let Some(slot) = x.get_mut(cluster + 1) {
                *slot += glyph.x_advance + self.interval_px;
            }
        }
        for b in 1..x.len() {
            x[b] += x[b - 1];
        }
    }
}
