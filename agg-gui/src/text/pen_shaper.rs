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
//! proves without shaping: for a font whose positioning only places marks and
//! whose substitutions never make more glyphs than characters of ASCII text
//! ([`ascii_bound_of`]) each glyph advances by at most the widest advance in
//! its `hmtx` (any substitute is a glyph of the font too), so `n` ASCII
//! characters the font maps itself, which shape to at most `n` glyphs, span at
//! most `n` times that plus the letter-spacing interval. Fonts with kerning,
//! tracking, AAT morphing, reachable multiple substitution or other
//! positioning, and lines with any other character, are shaped. The bound is
//! worked out once per font (`BOUNDS`), at the first fit check.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

use ttf_parser::gpos::PositioningSubtable;
use ttf_parser::gsub::{SingleSubstitution, SubstitutionSubtable};
use ttf_parser::GlyphId;

use super::shape_cache::{clustered_glyphs, shaping_features};
use super::Font;

/// Measures texts from one parsed face; made by [`with_pen_shaper`].
pub(crate) struct PenShaper<'a> {
    font: &'a Font,
    face: &'a rustybuzz::Face<'a>,
    size: f64,
    interval_px: f64,
    /// What the unshaped fit check knows of the font, looked up at the first
    /// check (a wrap at unbounded width never asks).
    bound: OnceCell<Option<AsciiBound>>,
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
            bound: OnceCell::new(),
        })
    })
}

/// Of a font whose shaping keeps the pen within its glyphs' advances for
/// ASCII text ([`ascii_bound_of`]): the widest advance among its glyphs, in
/// ems, and which ASCII bytes it maps to a glyph of its own (a line with any
/// other byte is shaped, as the font stack may draw it from a fallback).
#[derive(Clone, Copy, Debug)]
pub(super) struct AsciiBound {
    pub(super) widest_em: f64,
    pub(super) mapped: [bool; 128],
}

thread_local! {
    /// [`ascii_bound_of`] per font shaping identity: the scan reads every
    /// glyph's advance and walks the substitutions, too much for every wrap
    /// (every keystroke). Fonts are few; the map is cleared if it grows.
    static BOUNDS: RefCell<HashMap<u64, Option<AsciiBound>>> = RefCell::new(HashMap::new());
}

#[cfg(test)]
thread_local! {
    /// How many fonts [`cached_ascii_bound`] has scanned (tests).
    pub(super) static BOUND_SCANS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`ascii_bound_of`] `face`, the primary face of `font`, cached.
fn cached_ascii_bound(font: &Font, face: &ttf_parser::Face<'_>) -> Option<AsciiBound> {
    let key = font.shape_id();
    if let Some(found) = BOUNDS.with(|b| b.borrow().get(&key).copied()) {
        return found;
    }
    let bound = ascii_bound_of(face);
    #[cfg(test)]
    BOUND_SCANS.with(|n| n.set(n.get() + 1));
    BOUNDS.with(|b| {
        let mut b = b.borrow_mut();
        if b.len() >= 64 {
            b.clear();
        }
        b.insert(key, bound);
    });
    bound
}

/// The [`AsciiBound`] of `face`, or `None` when shaping ASCII text in it can
/// move the pen further than its glyphs' advances or make more glyphs than
/// characters:
///
/// - kerning (`kern`, AAT `kerx`), tracking (`trak`) or AAT morphing (`morx`,
///   `mort`, which can insert glyphs);
/// - a GPOS lookup that does more than attach marks;
/// - a GSUB multiple substitution (one glyph into several) of a glyph ASCII
///   text can reach ([`ascii_can_multiply`]).
///
/// Ligatures and single or alternate substitutions keep the bound: they make
/// fewer glyphs, or other glyphs of the same font. Only ASCII bytes the font
/// maps itself count, so its fallbacks never take part.
pub(super) fn ascii_bound_of(face: &ttf_parser::Face<'_>) -> Option<AsciiBound> {
    let raw = |tag: &[u8; 4]| {
        face.raw_face()
            .table(ttf_parser::Tag::from_bytes(tag))
            .is_some()
    };
    let tables = face.tables();
    if tables.kern.is_some() || [b"kerx", b"trak", b"morx", b"mort"].into_iter().any(raw) {
        return None;
    }
    let gpos_marks_only = tables.gpos.is_none_or(|gpos| {
        gpos.lookups.into_iter().all(|lookup| {
            lookup
                .subtables
                .into_iter::<PositioningSubtable>()
                .all(|sub| {
                    matches!(
                        sub,
                        PositioningSubtable::MarkToBase(_)
                            | PositioningSubtable::MarkToLigature(_)
                            | PositioningSubtable::MarkToMark(_)
                    )
                })
        })
    });
    if !gpos_marks_only {
        return None;
    }
    let mut mapped = [false; 128];
    for (b, slot) in mapped.iter_mut().enumerate() {
        *slot = face.glyph_index(b as u8 as char).is_some_and(|g| g.0 != 0);
    }
    if ascii_can_multiply(face, &mapped) {
        return None;
    }
    let upem = face.units_per_em().max(1) as f64;
    let widest = (0..face.number_of_glyphs())
        .filter_map(|g| face.glyph_hor_advance(GlyphId(g)))
        .max()
        .unwrap_or(0);
    Some(AsciiBound {
        widest_em: widest as f64 / upem,
        mapped,
    })
}

/// Whether a GSUB multiple substitution covers a glyph that text of the
/// `mapped` ASCII bytes can reach. Reach is followed through every
/// substitution regardless of its context or feature (a contextual lookup
/// applies lookups of the same list, which are followed themselves), so it
/// over-approximates what shaping can produce: `false` is certain.
pub(super) fn ascii_can_multiply(face: &ttf_parser::Face<'_>, mapped: &[bool; 128]) -> bool {
    let Some(gsub) = face.tables().gsub else {
        return false;
    };
    let mut reached = vec![false; face.number_of_glyphs() as usize];
    let mut todo: Vec<GlyphId> = Vec::new();
    let reach = |g: GlyphId, reached: &mut [bool], todo: &mut Vec<GlyphId>| {
        if let Some(slot) = reached.get_mut(g.0 as usize) {
            if !*slot {
                *slot = true;
                todo.push(g);
            }
        }
    };
    for (b, _) in mapped.iter().enumerate().filter(|(_, m)| **m) {
        if let Some(g) = face.glyph_index(b as u8 as char) {
            reach(g, &mut reached, &mut todo);
        }
    }
    while let Some(g) = todo.pop() {
        for lookup in gsub.lookups {
            for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
                let Some(i) = sub.coverage().get(g) else {
                    continue;
                };
                match sub {
                    SubstitutionSubtable::Multiple(_) => return true,
                    SubstitutionSubtable::Single(SingleSubstitution::Format1 { delta, .. }) => {
                        reach(
                            GlyphId(g.0.wrapping_add(delta as u16)),
                            &mut reached,
                            &mut todo,
                        );
                    }
                    SubstitutionSubtable::Single(SingleSubstitution::Format2 {
                        substitutes,
                        ..
                    }) => {
                        if let Some(out) = substitutes.get(i) {
                            reach(out, &mut reached, &mut todo);
                        }
                    }
                    SubstitutionSubtable::Alternate(alt) => {
                        if let Some(set) = alt.alternate_sets.get(i) {
                            for out in set.alternates {
                                reach(out, &mut reached, &mut todo);
                            }
                        }
                    }
                    SubstitutionSubtable::Ligature(lig) => {
                        if let Some(set) = lig.ligature_sets.get(i) {
                            for l in set {
                                reach(l.glyph, &mut reached, &mut todo);
                            }
                        }
                    }
                    SubstitutionSubtable::ReverseChainSingle(rev) => {
                        if let Some(out) = rev.substitutes.get(i) {
                            reach(out, &mut reached, &mut todo);
                        }
                    }
                    SubstitutionSubtable::Context(_) | SubstitutionSubtable::ChainContext(_) => {}
                }
            }
        }
    }
    false
}

impl PenShaper<'_> {
    /// Whether `text` is certainly no wider than `max_width` without shaping
    /// it (see the module header); `false` means "shape it to find out".
    pub(crate) fn surely_fits(&self, text: &str, max_width: f64) -> bool {
        let Some(bound) = *self
            .bound
            .get_or_init(|| cached_ascii_bound(self.font, self.face))
        else {
            return false;
        };
        let per_char = (bound.widest_em * self.size + self.interval_px).max(0.0);
        text.len() as f64 * per_char <= max_width
            && text
                .bytes()
                .all(|b| bound.mapped.get(b as usize).copied().unwrap_or(false))
    }

    /// The advance of `text`, the same number [`measure_advance`](super::measure_advance)
    /// gives for it to the last bit (the same glyphs, each with the
    /// letter-spacing interval, summed in the same order), without putting
    /// `text` in the shape cache. For measuring many texts once each, such as
    /// the colour runs of a long line scrolled out of view
    /// (`TextArea::paint_highlighted_line`), which would evict the UI's labels.
    pub(crate) fn advance(&mut self, text: &str) -> f64 {
        if text.is_empty() {
            return std::iter::empty::<f64>().sum();
        }
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        let output = rustybuzz::shape(self.face, shaping_features(self.font), buffer);
        clustered_glyphs(self.font, text, self.size, &output)
            .iter()
            .map(|(_, g)| g.x_advance + self.interval_px)
            .sum()
    }

    /// The pen position at every byte boundary of `text` from ONE shaping of
    /// the whole text, into `run`: `run.x[b]` is the summed advance (with the
    /// letter-spacing interval, as [`measure_advance`](super::measure_advance)
    /// adds it) of every glyph whose cluster starts before byte `b`, so
    /// `x[e] - x[s]` is the width of `text[s..e]` without shaping that slice
    /// again, for `s` and `e` where clusters start (`run.cluster_start`, true
    /// at the end of the text too). A cluster's whole advance counts at its
    /// first byte, so a range starting or ending inside one is measured wrong:
    /// break only between clusters, where text that is drawn as one thing (a
    /// letter and its accents, an emoji sequence, a ligature) is not split.
    /// Kerning and contextual forms across `s` are those of the whole text,
    /// which is what the text looks like where it sits in the line. `run` is
    /// reused as the output buffer.
    pub(crate) fn pen_positions(&mut self, text: &str, run: &mut PenRun) {
        let PenRun { x, cluster_start } = run;
        x.clear();
        x.resize(text.len() + 1, 0.0);
        cluster_start.clear();
        cluster_start.resize(text.len() + 1, false);
        cluster_start[text.len()] = true;
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        let output = rustybuzz::shape(self.face, shaping_features(self.font), buffer);
        let glyphs = clustered_glyphs(self.font, text, self.size, &output);
        for (cluster, glyph) in glyphs {
            // Advances land on the cluster's start byte, summed below.
            if let Some(slot) = x.get_mut(cluster + 1) {
                *slot += glyph.x_advance + self.interval_px;
            }
            if let Some(start) = cluster_start.get_mut(cluster) {
                *start = true;
            }
        }
        for b in 1..x.len() {
            x[b] += x[b - 1];
        }
    }
}

/// The output of [`PenShaper::pen_positions`]: pen positions and cluster
/// starts by byte.
#[derive(Default)]
pub(crate) struct PenRun {
    pub(crate) x: Vec<f64>,
    pub(crate) cluster_start: Vec<bool>,
}

impl PenRun {
    /// The first cluster start after byte `b` (the end of the text at most).
    pub(crate) fn next_cluster(&self, b: usize) -> usize {
        let len = self.cluster_start.len().saturating_sub(1);
        (b + 1..len).find(|&i| self.cluster_start[i]).unwrap_or(len)
    }
}
