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
//!
//! A monospaced code font goes further. When every glyph ASCII text can reach
//! has the same advance, no substitution ASCII text can reach joins glyphs (a
//! ligature) or splits one, and none of them is a mark, shaping a line of the
//! bytes the font maps makes one glyph per byte, each of that advance
//! ([`AsciiBound::uniform_units`]). [`PenShaper::advance`] and
//! [`PenShaper::pen_positions`] then sum the advance without shaping: the
//! same numbers, added in the same order, so the same bits. Cascadia Code is
//! such a font (its ligatures are contextual alternates of the same width), so
//! a megabyte line of minified JSON wraps and measures without being shaped.
//!
//! [`PenShaper::advance_with`] and [`PenShaper::pen_positions_with`] shape
//! under the script and direction of [`TextShapeHints`] (`shape_hints.rs`),
//! for a window of a longer text measured as the whole shapes it. The
//! one-advance sum serves them only for hints shaped left to right under
//! rustybuzz's default shaper ([`TextShapeHints::default_ltr_shaping`]):
//! the lookups it is proven over are those of [`DEFAULT_FEATURES`]
//! ([`default_gsub_lookups`]), in any script of the font, and a
//! right-to-left shaping adds features (`rtla`, `rtlm`) it does not look at,
//! as the Arabic, Hangul, Indic and universal shapers add features of their
//! own (`init`, `ljmo`, `nukt`, `half`, `rphf` and others). Text measured
//! under any other hints is shaped.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

use ttf_parser::gpos::PositioningSubtable;
use ttf_parser::gsub::{SingleSubstitution, SubstitutionSubtable};
use ttf_parser::GlyphId;

use super::shape_cache::{clustered_glyphs, shaping_features};
use super::{Font, TextShapeHints};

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
    /// The advance, in font units, of every glyph text of the `mapped` bytes
    /// can reach, when shaping such text makes exactly one glyph per byte
    /// ([`uniform_advance_of`]); `None` otherwise.
    pub(super) uniform_units: Option<i32>,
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
    /// The text and hints of every measure a [`PenShaper`] took while
    /// [`record_pen_hints`] runs (tests).
    static PEN_HINTS: RefCell<Option<Vec<(String, TextShapeHints)>>> = const { RefCell::new(None) };
}

/// Run `f`, returning with its result every text a [`PenShaper`] measured
/// on this thread meanwhile, with its hints, in order (tests: which script
/// and direction the windows of a row were shaped under).
#[cfg(test)]
pub(crate) fn record_pen_hints<R>(f: impl FnOnce() -> R) -> (R, Vec<(String, TextShapeHints)>) {
    PEN_HINTS.with(|h| *h.borrow_mut() = Some(Vec::new()));
    let r = f();
    let got = PEN_HINTS
        .with(|h| h.borrow_mut().take())
        .unwrap_or_default();
    (r, got)
}

/// Note `text` and `hints` for [`record_pen_hints`] (tests only).
fn note_hints(text: &str, hints: &TextShapeHints) {
    #[cfg(test)]
    PEN_HINTS.with(|h| {
        if let Some(got) = h.borrow_mut().as_mut() {
            got.push((text.to_owned(), *hints));
        }
    });
    #[cfg(not(test))]
    let _ = (text, hints);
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
    let reached = ascii_reach(face, &mapped)?;
    let upem = face.units_per_em().max(1) as f64;
    let widest = (0..face.number_of_glyphs())
        .filter_map(|g| face.glyph_hor_advance(GlyphId(g)))
        .max()
        .unwrap_or(0);
    Some(AsciiBound {
        widest_em: widest as f64 / upem,
        mapped,
        uniform_units: uniform_advance_of(face, &reached),
    })
}

/// The one advance, in font units, of every glyph in `reached` (the glyphs
/// ASCII text can reach, [`ascii_reach`]) of a font whose shaping of such
/// text makes one glyph per byte at that advance; `None` when it might not:
///
/// - a ligature substitution of a reachable glyph in a lookup shaping can
///   apply ([`default_gsub_lookups`]), which makes fewer glyphs than bytes;
/// - a reachable glyph classed as a mark (shaping zeroes a mark's advance);
/// - reachable glyphs of different advances.
///
/// The caller has already ruled out kerning, positioning beyond marks and
/// reachable multiple substitutions ([`ascii_bound_of`]). agg-gui shapes
/// every face at its default instance (it sets no variation coordinates), so
/// a variable font's advances are its `hmtx` advances, read here.
pub(super) fn uniform_advance_of(face: &ttf_parser::Face<'_>, reached: &[bool]) -> Option<i32> {
    let glyphs = || {
        reached
            .iter()
            .enumerate()
            .filter(|(_, r)| **r)
            .map(|(g, _)| GlyphId(g as u16))
    };
    if let Some(gsub) = face.tables().gsub {
        let active = default_gsub_lookups(face);
        for (i, lookup) in gsub.lookups.into_iter().enumerate() {
            if !active.get(i).copied().unwrap_or(true) {
                continue;
            }
            for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
                if let SubstitutionSubtable::Ligature(lig) = sub {
                    if glyphs().any(|g| lig.coverage.get(g).is_some()) {
                        return None;
                    }
                }
            }
        }
    }
    if let Some(gdef) = face.tables().gdef {
        if glyphs().any(|g| gdef.glyph_class(g) == Some(ttf_parser::gdef::GlyphClass::Mark)) {
            return None;
        }
    }
    let mut advances = glyphs().map(|g| face.glyph_hor_advance(g));
    let first = advances.next()??;
    advances
        .all(|a| a == Some(first))
        .then_some(i32::from(first))
}

/// Features a shaping of ASCII text in agg-gui may turn on: HarfBuzz's
/// (and rustybuzz's) defaults for horizontal left-to-right text, the
/// fraction features (on only around U+2044, listed to stay on the safe
/// side), the tabular digits agg-gui asks for (`shaping_features`), and the
/// private tags rustybuzz always enables (`Harf`, `HARF`, `Buzz`, `BUZZ`),
/// which a font may use for lookups of its own. A language system's
/// required feature is on too, whatever its tag ([`is_default_feature`]).
const DEFAULT_FEATURES: [&[u8; 4]; 27] = [
    b"rvrn", b"ltra", b"ltrm", b"frac", b"numr", b"dnom", b"abvm", b"blwm", b"ccmp", b"locl",
    b"mark", b"mkmk", b"rlig", b"calt", b"clig", b"curs", b"dist", b"kern", b"liga", b"rand",
    b"rclt", b"tnum", b"trak", b"Harf", b"HARF", b"Buzz", b"BUZZ",
];

/// Whether feature `index` of a GSUB (tagged `tag`) can apply to a default
/// shaping: its tag is one of [`DEFAULT_FEATURES`], or it is the required
/// feature of a language system (`required`).
pub(super) fn is_default_feature(tag: ttf_parser::Tag, index: u16, required: &[u16]) -> bool {
    required.contains(&index)
        || DEFAULT_FEATURES
            .iter()
            .any(|t| tag == ttf_parser::Tag::from_bytes(t))
}

/// The required feature of every language system of `gsub`, by index.
fn required_features(gsub: &ttf_parser::opentype_layout::LayoutTable<'_>) -> Vec<u16> {
    let mut out = Vec::new();
    for script in gsub.scripts {
        let systems = script.default_language.into_iter().chain(script.languages);
        out.extend(systems.filter_map(|sys| sys.required_feature));
    }
    out
}

/// The GSUB lookups, by index, a shaping with [`DEFAULT_FEATURES`] can
/// apply: those of every such feature (in any script, and as the feature
/// variation for the default instance replaces them), and every lookup a
/// contextual lookup among them calls, transitively. Off-by-default features
/// (`ordn`, the stylistic sets) are left out, so a ligature only they apply
/// does not count.
pub(super) fn default_gsub_lookups(face: &ttf_parser::Face<'_>) -> Vec<bool> {
    let Some(gsub) = face.tables().gsub else {
        return Vec::new();
    };
    let mut active = vec![false; gsub.lookups.len() as usize];
    let mut todo: Vec<u16> = Vec::new();
    let mark = |i: u16, active: &mut Vec<bool>, todo: &mut Vec<u16>| {
        if let Some(slot) = active.get_mut(i as usize) {
            if !*slot {
                *slot = true;
                todo.push(i);
            }
        }
    };
    let variation = gsub
        .variations
        .and_then(|v| Some((v, v.find_index(face.variation_coordinates())?)));
    let required = required_features(&gsub);
    for (fi, feature) in gsub.features.into_iter().enumerate() {
        if !is_default_feature(feature.tag, fi as u16, &required) {
            continue;
        }
        for i in feature.lookup_indices {
            mark(i, &mut active, &mut todo);
        }
        if let Some((v, vi)) = variation {
            if let Some(sub) = v.find_substitute(fi as u16, vi) {
                for i in sub.lookup_indices {
                    mark(i, &mut active, &mut todo);
                }
            }
        }
    }
    while let Some(i) = todo.pop() {
        let Some(lookup) = gsub.lookups.get(i) else {
            continue;
        };
        let mut nested = Vec::new();
        for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
            nested_lookups(&sub, &mut nested);
        }
        for n in nested {
            mark(n, &mut active, &mut todo);
        }
    }
    active
}

/// The lookups a contextual substitution `sub` calls, into `out`.
fn nested_lookups(sub: &SubstitutionSubtable<'_>, out: &mut Vec<u16>) {
    use ttf_parser::opentype_layout::{ChainedContextLookup, ContextLookup};
    match sub {
        SubstitutionSubtable::Context(ctx) => match ctx {
            ContextLookup::Format1 { sets, .. } | ContextLookup::Format2 { sets, .. } => {
                for set in *sets {
                    for rule in set {
                        out.extend(rule.lookups.into_iter().map(|r| r.lookup_list_index));
                    }
                }
            }
            ContextLookup::Format3 { lookups, .. } => {
                out.extend(lookups.into_iter().map(|r| r.lookup_list_index));
            }
        },
        SubstitutionSubtable::ChainContext(ctx) => match ctx {
            ChainedContextLookup::Format1 { sets, .. }
            | ChainedContextLookup::Format2 { sets, .. } => {
                for set in *sets {
                    for rule in set {
                        out.extend(rule.lookups.into_iter().map(|r| r.lookup_list_index));
                    }
                }
            }
            ChainedContextLookup::Format3 { lookups, .. } => {
                out.extend(lookups.into_iter().map(|r| r.lookup_list_index));
            }
        },
        _ => {}
    }
}

/// Whether a GSUB multiple substitution covers a glyph that text of the
/// `mapped` ASCII bytes can reach. Reach is followed through every
/// substitution regardless of its context or feature (a contextual lookup
/// applies lookups of the same list, which are followed themselves), so it
/// over-approximates what shaping can produce: `false` is certain.
#[cfg(test)]
pub(super) fn ascii_can_multiply(face: &ttf_parser::Face<'_>, mapped: &[bool; 128]) -> bool {
    ascii_reach(face, mapped).is_none()
}

/// The glyphs text of the `mapped` ASCII bytes can reach, by glyph id, found
/// as [`ascii_can_multiply`] describes; `None` when a multiple substitution
/// covers one of them.
pub(super) fn ascii_reach(face: &ttf_parser::Face<'_>, mapped: &[bool; 128]) -> Option<Vec<bool>> {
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
    let Some(gsub) = face.tables().gsub else {
        return Some(reached);
    };
    while let Some(g) = todo.pop() {
        for lookup in gsub.lookups {
            for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
                let Some(i) = sub.coverage().get(g) else {
                    continue;
                };
                match sub {
                    SubstitutionSubtable::Multiple(_) => return None,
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
    Some(reached)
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

    /// The pen step of each byte of `text` (a glyph's advance plus the
    /// letter-spacing interval, as the shaped path adds them), when the font
    /// shapes it one glyph per byte at one advance (see the module header).
    pub(crate) fn uniform_step(&self, text: &str) -> Option<f64> {
        let bound = self
            .bound
            .get_or_init(|| cached_ascii_bound(self.font, self.face))
            .as_ref()?;
        let units = bound.uniform_units?;
        let mapped = text
            .bytes()
            .all(|b| bound.mapped.get(b as usize).copied().unwrap_or(false));
        // The scale and the product are those of `clustered_glyphs`.
        let scale = self.size / self.font.units_per_em() as f64;
        mapped.then_some(units as f64 * scale + self.interval_px)
    }

    /// [`uniform_step`](Self::uniform_step) for a shaping under `hints`:
    /// none unless they shape left to right under the default shaper
    /// ([`TextShapeHints::default_ltr_shaping`], see the module header).
    fn uniform_step_with(&self, text: &str, hints: &TextShapeHints) -> Option<f64> {
        if !hints.default_ltr_shaping() {
            return None;
        }
        self.uniform_step(text)
    }

    /// The advance of `text`, the same number [`measure_advance`](super::measure_advance)
    /// gives for it to the last bit (the same glyphs, each with the
    /// letter-spacing interval, summed in the same order), without putting
    /// `text` in the shape cache. For measuring many texts once each, such as
    /// the colour runs of a long line scrolled out of view
    /// (`TextArea::paint_highlighted_line`), which would evict the UI's labels.
    pub(crate) fn advance(&mut self, text: &str) -> f64 {
        self.advance_with(text, &TextShapeHints::default())
    }

    /// [`advance`](Self::advance) shaped under `hints`: the same number
    /// [`measure_advance_with`](super::measure_advance_with) gives.
    pub(crate) fn advance_with(&mut self, text: &str, hints: &TextShapeHints) -> f64 {
        note_hints(text, hints);
        if text.is_empty() {
            return std::iter::empty::<f64>().sum();
        }
        if let Some(step) = self.uniform_step_with(text, hints) {
            return std::iter::repeat_n(step, text.len()).sum();
        }
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        hints.apply(&mut buffer);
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
    /// which is what the text looks like where it sits in the line. The
    /// advances are summed in the text's order, so under a right-to-left
    /// shaping `x[b]` is the advance of the text before `b`, not where a
    /// drawing of the text, which runs from the right, puts the glyph at
    /// `b`. `run` is reused as the output buffer.
    pub(crate) fn pen_positions(&mut self, text: &str, run: &mut PenRun) {
        self.pen_positions_with(text, &TextShapeHints::default(), run);
    }

    /// [`pen_positions`](Self::pen_positions) from one shaping of `text`
    /// under `hints`.
    pub(crate) fn pen_positions_with(
        &mut self,
        text: &str,
        hints: &TextShapeHints,
        run: &mut PenRun,
    ) {
        note_hints(text, hints);
        let PenRun { x, cluster_start } = run;
        x.clear();
        x.resize(text.len() + 1, 0.0);
        cluster_start.clear();
        if let Some(step) = self.uniform_step_with(text, hints) {
            // One glyph per byte (see the module header): each byte starts a
            // cluster, and the pen moves by the same sum the shaped path adds.
            cluster_start.resize(text.len() + 1, true);
            for b in 1..x.len() {
                x[b] = x[b - 1] + (0.0 + step);
            }
            return;
        }
        cluster_start.resize(text.len() + 1, false);
        cluster_start[text.len()] = true;
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        hints.apply(&mut buffer);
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
