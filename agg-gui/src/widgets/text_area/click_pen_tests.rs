//! Tests that a click, the caret and a vertical caret move on a row of a
//! [`TextArea`] agree with where the row is painted (`row_x.rs`): for every
//! bundled font (a code font, a kerned proportional font, a script font with
//! contextual forms, the UI font) and rows short and long, the caret of a
//! boundary is drawn at the pen a drawing of the whole row puts that
//! boundary's glyph at, a click there lands on that boundary, and moving the
//! caret up from the same boundary of an identical row below keeps it there.
//!
//! The rows start in Latin and go on in Greek, Cyrillic, CJK, code ligatures
//! and kerning pairs: a click placed by summing each character's own
//! advance drifts from the painted text by every kerning pair and contextual
//! form before it, a hundred characters on such a row. A click and a key in
//! a long row shape a window of it, not the row.
//!
//! Every boundary, inside clusters too, is also checked on rows of
//! right-to-left text (whose pens are the advance of the text before each
//! boundary), combining marks, joined and skin-toned emoji and tabs, on rows
//! aligned left, centred and right, and on the rows of a wrapped line.

use std::sync::Arc;

use super::row_pens::LONG_ROW;
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::{record_pen_hints, with_pen_shaper, PenRun};
use crate::widget::Widget;

/// Pieces of a row that starts in Latin and goes on in other scripts.
const MIXED: &[&str] = &[
    "\u{3A9}\u{3BC}\u{3AD}\u{3B3}\u{3B1} ",
    "\u{416}\u{443}\u{43A} ",
    "\u{65E5}\u{672C}\u{8A9E}",
    "\u{3072}\u{3089}\u{30AB}\u{30BF}",
    "->",
    "=>",
    "!=",
    "fi",
    "AV",
    "To",
    "Wa",
    " ",
    "word ",
    "0x1F, ",
];

const SIZE: f64 = 14.0;

/// A deterministic generator (64-bit LCG), so failures replay.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
}

/// `lead` and then pieces of [`MIXED`] at random, at least `bytes` long,
/// with no trailing whitespace (which a row leaves out of its text).
fn row_text(lead: &str, bytes: usize, seed: u64) -> String {
    let mut rng = Lcg(seed);
    let mut text = lead.to_owned();
    while text.len() < bytes {
        text.push_str(MIXED[rng.below(MIXED.len())]);
    }
    text.push('x');
    text
}

fn font(bytes: &'static [u8]) -> Arc<Font> {
    Arc::new(Font::from_slice(bytes).expect("font"))
}

fn fonts() -> Vec<(&'static str, Arc<Font>)> {
    vec![
        (
            "cascadia",
            font(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")),
        ),
        (
            "liberation",
            font(include_bytes!(
                "../../../../demo/assets/LiberationSans-Regular.ttf"
            )),
        ),
        (
            "pacifico",
            font(include_bytes!("../../../../demo/assets/Pacifico.ttf")),
        ),
        ("ui", Arc::new(crate::fonts::standard_ui_font())),
    ]
}

/// The rows checked: a short one and a long one (measured through its
/// checkpoints), with the share of their boundaries checked.
fn rows() -> Vec<(&'static str, String, usize)> {
    vec![
        ("short", row_text("let total -> ", 3800, 17), 1),
        ("long", row_text("let total -> ", 12 * 1024, 23), 40),
    ]
}

/// An unwrapped area on `text`, laid out.
fn area(font: &Arc<Font>, text: &str) -> TextArea {
    let mut ta = TextArea::new(Arc::clone(font))
        .with_font_size(SIZE)
        .with_word_wrap(false)
        .with_text(text);
    ta.layout(Size::new(400.0, 120.0));
    ta
}

/// The char boundaries of `text` checked: every `every`-th one, the ends
/// included.
fn checked_boundaries(text: &str, every: usize) -> Vec<usize> {
    let mut rng = Lcg(5);
    let mut out: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .filter(|_| every <= 1 || rng.below(every) == 0)
        .collect();
    out.push(text.len());
    out
}

/// The pen of every byte of `text` in one drawing of the whole row
/// (`fill_text` shapes it so, from the row's own characters).
fn painted(font: &Font, text: &str) -> PenRun {
    let mut run = PenRun::default();
    with_pen_shaper(font, SIZE, |s| s.pen_positions(text, &mut run));
    run
}

/// How far a click meant for boundary `want` that landed on `got` is off,
/// in characters and in pixels of the painted row.
fn miss(text: &str, run: &PenRun, want: usize, got: usize) -> (usize, f64) {
    let (a, b) = (want.min(got), want.max(got));
    let chars = text.get(a..b).map_or(0, |s| s.chars().count());
    let pen = |i: usize| {
        let c = (0..=i).rev().find(|&c| run.cluster_start[c]).unwrap_or(0);
        run.x[c]
    };
    (chars, (pen(got) - pen(want)).abs())
}

/// Misses gathered over a row: how many, the most characters and pixels.
#[derive(Default)]
struct Misses {
    count: usize,
    chars: usize,
    px: f64,
    first: Option<String>,
}

impl Misses {
    fn note(&mut self, (chars, px): (usize, f64), what: String) {
        self.count += 1;
        self.chars = self.chars.max(chars);
        self.px = self.px.max(px);
        self.first.get_or_insert(what);
    }

    fn report(&self, name: &str) -> Option<String> {
        (self.count > 0).then(|| {
            format!(
                "{name}: {} misses, up to {} chars ({:.1} px); first {}",
                self.count,
                self.chars,
                self.px,
                self.first.as_deref().unwrap_or("")
            )
        })
    }
}

/// Whether landing on `got` for boundary `want` is right: it is `want`, or
/// an earlier boundary the caret draws at the same x (past a character of
/// no advance, where the first of equal boundaries is taken).
fn lands(ta: &TextArea, want: usize, got: usize) -> bool {
    got == want
        || (got < want && (ta.pos_for_cursor(got).x - ta.pos_for_cursor(want).x).abs() < 1e-6)
}

#[test]
fn a_click_at_the_painted_x_of_a_boundary_lands_on_it_and_the_caret_is_drawn_there() {
    let mut failures = Vec::new();
    for (font_name, font) in fonts() {
        for (row_name, text, every) in rows() {
            let name = format!("{font_name} {row_name}");
            let ta = area(&font, &text);
            assert_eq!(
                super::long_row::is_long(&ta.rows().get(0).expect("a row")),
                row_name == "long",
                "{name}: setup"
            );
            let run = painted(&font, &text);
            let origin = ta.pos_for_cursor(0);
            let y = origin.y + ta.cached_line_h * 0.5;
            let (mut carets, mut clicks) = (Misses::default(), Misses::default());
            for b in checked_boundaries(&text, every) {
                let caret = ta.pos_for_cursor(b).x - origin.x;
                // Where the painted row has this boundary: the pen of its
                // glyph, or, inside a cluster, an even share of it.
                let at = painted_pen(&text, &run, b);
                if (caret - at).abs() > 1e-6 {
                    carets.note(
                        (0, (caret - at).abs()),
                        format!("caret at {b} drawn at {caret}, painted at {at}"),
                    );
                }
                let got = ta.byte_offset_at(Point::new(origin.x + at, y));
                if !lands(&ta, b, got) {
                    clicks.note(
                        miss(&text, &run, b, got),
                        format!("click at {at} for {b} landed on {got}"),
                    );
                }
            }
            failures.extend(carets.report(&format!("{name} caret")));
            failures.extend(clicks.report(&format!("{name} click")));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn moving_the_caret_up_keeps_its_painted_column() {
    let mut failures = Vec::new();
    for (font_name, font) in fonts() {
        for (row_name, text, every) in rows() {
            let name = format!("{font_name} {row_name}");
            let mut ta = area(&font, &format!("{text}\n{text}"));
            let below = text.len() + 1;
            let run = painted(&font, &text);
            let mut misses = Misses::default();
            for b in checked_boundaries(&text, every * 8) {
                ta.set_anchor_and_caret(below + b, below + b);
                ta.move_lines(-1, false);
                let got = ta.cursor();
                if !lands(&ta, b, got) {
                    misses.note(miss(&text, &run, b, got), format!("{b} went to {got}"));
                }
            }
            failures.extend(misses.report(&format!("{name} up")));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The rows checked are one short row, shaped whole, and one long row,
/// whose click resumes from a checkpoint.
#[test]
fn the_long_row_checked_is_measured_through_checkpoints() {
    assert!(rows()[1].1.len() >= 2 * LONG_ROW);
    assert!(rows()[0].1.len() < LONG_ROW);
}

/// A click, a key and a paint in the middle of a long proportional-font row
/// shape a window or two of it, never the row.
#[test]
fn a_click_and_a_key_in_a_long_row_shape_a_window_of_it() {
    let (_, font) = fonts().remove(1);
    let text = row_text("let total -> ", 256 * 1024, 31);
    let mut ta = area(&font, &text);
    let at = crate::widgets::text_field_core::floor_char_boundary(&text, text.len() / 2);
    ta.set_anchor_and_caret(at, at);
    ta.ensure_cursor_visible();
    ta.layout(Size::new(400.0, 120.0));
    let y = ta.pos_for_cursor(at).y + 1.0;
    let ((), shaped) = record_pen_hints(|| {
        for x in [20.0, 200.0, 380.0] {
            ta.byte_offset_at(Point::new(x, y));
        }
        ta.on_event(&Event::KeyDown {
            key: Key::ArrowRight,
            modifiers: Modifiers::default(),
        });
        ta.layout(Size::new(400.0, 120.0));
        ta.paint(&mut PaintRecorder::new());
    });
    let bytes: usize = shaped.iter().map(|(t, _)| t.len()).sum();
    assert!(bytes < 4 * LONG_ROW, "{bytes} bytes shaped");
}

/// Where a drawing of the whole row shaped into `run` has char boundary `b`
/// of `text`, as `row_x.rs` promises it: the pen of the cluster starting
/// there, or, inside a cluster, its start's pen plus an even share per
/// character of the cluster's advance. (A right-to-left row's pens are the
/// advance of the text before each boundary.)
pub(super) fn painted_pen(text: &str, run: &PenRun, b: usize) -> f64 {
    if run.cluster_start[b] {
        return run.x[b];
    }
    let c = (0..b).rev().find(|&c| run.cluster_start[c]).unwrap_or(0);
    let n = run.next_cluster(b);
    let chars = |a: usize, z: usize| text[a..z].chars().count() as f64;
    run.x[c] + (run.x[n] - run.x[c]) * chars(c, b) / chars(c, n)
}

/// The pens of `text` in one shaping of all of it under its own hints, as a
/// row of it is measured.
fn row_run(font: &Font, text: &str) -> PenRun {
    let hints = crate::text::TextShapeHints::of_text(text);
    let mut run = PenRun::default();
    with_pen_shaper(font, SIZE, |s| s.pen_positions_with(text, &hints, &mut run));
    run
}

/// Check every char boundary of every row of `ta` (laid out) that the caret
/// is drawn on that row for: the caret is drawn at its pen ([`painted_pen`])
/// from the row's start, and a click there lands on it. Returns the misses
/// and how many boundaries were checked.
fn check_rows(ta: &TextArea, font: &Font, name: &str) -> (Vec<String>, usize) {
    let (mut out, mut checked) = (Vec::new(), 0);
    for (i, row) in ta.cached_lines().iter().enumerate() {
        let run = row_run(font, &row.text);
        let x0 = ta.line_x_start(&row.as_row());
        let y = ta.line_baseline_y(i);
        let ends = row.text.char_indices().map(|(b, _)| b);
        for b in ends.chain(std::iter::once(row.text.len())) {
            let at = row.start + b;
            if ta.rows().row_for_byte(at) != i {
                continue;
            }
            checked += 1;
            let want = painted_pen(&row.text, &run, b);
            let caret = ta.pos_for_cursor(at).x - x0;
            if (caret - want).abs() > 1e-6 {
                out.push(format!(
                    "{name} row {i}: caret at {b} drawn at {caret}, not {want}"
                ));
            }
            let got = ta.byte_offset_at(Point::new(x0 + want, y));
            if !lands(ta, at, got) {
                out.push(format!(
                    "{name} row {i}: click at {want} for {at} landed on {got}"
                ));
            }
        }
    }
    (out, checked)
}

/// Liberation Sans with the emoji font behind it.
fn with_emoji() -> Arc<Font> {
    let emoji = font(include_bytes!(
        "../../../../demo/assets/NotoEmoji-Regular.ttf"
    ));
    Arc::new(
        Font::from_slice(include_bytes!(
            "../../../../demo/assets/LiberationSans-Regular.ttf"
        ))
        .expect("font")
        .with_fallback(emoji),
    )
}

/// Rows of right-to-left text, combining marks, emoji sequences (joined,
/// with a skin tone) and tabs: the caret and a click agree with the row's
/// pens at every boundary, inside clusters too.
#[test]
fn clicks_and_the_caret_agree_on_rows_of_every_kind() {
    let rows = [
        ("rtl", "\u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD} name 42, \u{5D0}\u{5D1}"),
        ("marks", "e\u{301}a\u{308}\u{323} cafe\u{301} n\u{303}o x\u{300}\u{301}\u{302}y"),
        (
            "emoji",
            "hi \u{1F469}\u{200D}\u{1F4BB} ok \u{1F44D}\u{1F3FD} \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} end",
        ),
        ("tabs", "a\tbc\t\tdef\tAV To\tx"),
    ];
    let fonts = [
        ("ui", Arc::new(crate::fonts::standard_ui_font())),
        ("liberation", with_emoji()),
    ];
    let mut failures = Vec::new();
    for (font_name, font) in &fonts {
        for (row_name, text) in rows {
            let ta = area(font, text);
            let (misses, checked) = check_rows(&ta, font, &format!("{font_name} {row_name}"));
            assert_eq!(
                checked,
                text.chars().count() + 1,
                "{row_name}: every boundary"
            );
            failures.extend(misses);
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// Rows aligned left, centred and right, and the rows of a wrapped line,
/// which start mid-line: the caret and a click agree with each row's pens.
#[test]
fn clicks_and_the_caret_agree_on_aligned_and_wrapped_rows() {
    let font = with_emoji();
    let text = "AVATAR To Wa fi e\u{301} \u{1F44D}\u{1F3FD} -> Tow";
    let mut failures = Vec::new();
    for align in [TextHAlign::Left, TextHAlign::Center, TextHAlign::Right] {
        let mut ta = TextArea::new(Arc::clone(&font))
            .with_font_size(SIZE)
            .with_word_wrap(false)
            .with_content_h_align(align)
            .with_text(text);
        ta.layout(Size::new(400.0, 120.0));
        let (misses, checked) = check_rows(&ta, &font, &format!("{align:?}"));
        assert_eq!(
            checked,
            text.chars().count() + 1,
            "{align:?}: every boundary"
        );
        failures.extend(misses);
    }
    let long = format!("{text} {}", row_text("let total -> ", 600, 41));
    let mut ta = TextArea::new(Arc::clone(&font))
        .with_font_size(SIZE)
        .with_text(&long);
    ta.layout(Size::new(220.0, 2000.0));
    assert!(ta.cached_lines().len() > 3, "setup: the line wraps");
    let (misses, checked) = check_rows(&ta, &font, "wrapped");
    assert!(
        checked > long.chars().count() / 2,
        "{checked} boundaries checked"
    );
    failures.extend(misses);
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
