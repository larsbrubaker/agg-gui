//! `Label::with_break_long_words`: a word wider than a wrapped label is broken
//! between characters, so all of it is drawn; breaks at spaces come first, and
//! without the option a label's lines are what they were.
//!
//! Each test lays the label out, paints it into a [`PaintRecorder`] that
//! measures with the real font, and reads the lines it drew. The cutting
//! itself is `text/break_lines.rs`.

use std::sync::Arc;

use super::paint_recorder::PaintRecorder;
use crate::font_settings::set_interval;
use crate::text::{clear_break_cache, measure_advance, record_pen_hints, shaping_count, Font};
use crate::widget::{paint_subtree, Widget};
use crate::widgets::{Label, LabelAlign};
use crate::{Color, Framebuffer, GfxCtx, Rect, Size};

const SIZE: f64 = 14.0;

fn face(bytes: &'static [u8]) -> Arc<Font> {
    Arc::new(Font::from_slice(bytes).expect("font"))
}

/// A monospaced face, whose text is measured without shaping it.
fn mono() -> Arc<Font> {
    face(include_bytes!("../../../demo/assets/CascadiaCode.ttf"))
}

/// A proportional face with kerning, Hebrew and Arabic.
fn kerned() -> Arc<Font> {
    face(include_bytes!("../../../demo/assets/Arial-Regular.ttf"))
}

fn breaking(text: &str, font: &Arc<Font>) -> Label {
    Label::new(text, Arc::clone(font))
        .with_font_size(SIZE)
        .with_wrap(true)
        .with_break_long_words(true)
}

/// Lay `label` out in `width` and paint it: each line drawn, with its x and
/// baseline.
fn drawn(label: &mut Label, width: f64) -> Vec<(String, f64, f64)> {
    let used = label.layout(Size::new(width, 1.0e6));
    label.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    let mut ctx = PaintRecorder::with_real_fonts();
    label.paint(&mut ctx);
    ctx.texts
}

fn lines(label: &mut Label, width: f64) -> Vec<String> {
    drawn(label, width).into_iter().map(|(t, _, _)| t).collect()
}

#[test]
fn a_word_wider_than_the_label_is_drawn_whole_over_several_lines() {
    let path = "/srv/data/AVAWATo/projects/2031/fixtures/WAVE_To_Yes-final(17).tar.gz";
    for font in [mono(), kerned()] {
        for width in [40.0, 75.5, 100.0, 133.3, 200.0] {
            let got = lines(&mut breaking(path, &font), width);
            assert!(got.len() > 1);
            assert_eq!(got.concat(), path, "every character, in order, once");
            for (i, line) in got.iter().enumerate() {
                let w = measure_advance(&font, line, SIZE);
                assert!(w <= width, "{line:?} is {w} wide in {width}");
                // Each line but the last is as full as it can be.
                if let Some(next) = got.get(i + 1) {
                    let more = format!("{line}{}", &next[..1]);
                    let w = measure_advance(&font, &more, SIZE);
                    assert!(w > width - 1.0, "{line:?} has room for more in {width}");
                }
            }
        }
    }
}

#[test]
fn without_the_option_the_word_stays_on_one_line() {
    let font = kerned();
    let word = "/a/path/that/is/far/too/wide/for/the/label";
    let text = format!("open {word}   now");
    let mut label = Label::new(text, Arc::clone(&font))
        .with_font_size(SIZE)
        .with_wrap(true);
    assert!(!label.breaks_long_words());
    assert_eq!(lines(&mut label, 80.0), ["open", word, "now"]);
    // Turned on, off and on again, the same label follows.
    label.set_break_long_words(true);
    let broken = lines(&mut label, 80.0);
    assert!(broken.len() > 3, "{broken:?}");
    label.set_break_long_words(false);
    assert_eq!(lines(&mut label, 80.0), ["open", word, "now"]);
    // An unwrapped label is one line either way.
    let mut single = breaking(word, &font).with_wrap(false);
    assert_eq!(lines(&mut single, 80.0), [word]);
}

#[test]
fn words_that_fit_break_at_the_same_spaces_as_without_the_option() {
    let text = "The quick brown fox, AVA To Wave, jumps over\nthe lazy dog.\n\nTen more \
                words follow here to fill a few lines of text.";
    for font in [mono(), kerned()] {
        for width in [90.0, 120.0, 151.7, 260.0, 900.0] {
            let mut plain = Label::new(text, Arc::clone(&font))
                .with_font_size(SIZE)
                .with_wrap(true);
            assert_eq!(
                drawn(&mut breaking(text, &font), width),
                drawn(&mut plain, width),
                "at {width}"
            );
        }
    }
}

#[test]
fn a_long_word_starts_a_line_and_the_text_goes_on_after_its_end() {
    let font = mono();
    // The whole pixels ten characters need.
    let ten = measure_advance(&font, "0123456789", SIZE).ceil();
    assert_eq!(
        lines(&mut breaking("cp abcdefghijklmnopqrstuvw x yz", &font), ten),
        ["cp", "abcdefghij", "klmnopqrst", "uvw x yz"]
    );
    // A width of exactly ten characters holds ten on every line.
    let exact = measure_advance(&font, "0123456789", SIZE);
    let mut label = breaking(&"0123456789".repeat(40), &font).with_enforce_integer_bounds(false);
    let got = lines(&mut label, exact);
    assert_eq!(got, vec!["0123456789"; 40]);
}

#[test]
fn spaces_inside_a_line_show_as_written() {
    let font = mono();
    // The whole pixels ten characters need.
    let ten = measure_advance(&font, "0123456789", SIZE).ceil();
    // Indentation and runs of spaces stay; a tab is a space; the spaces a
    // line breaks at, or ends in, are not drawn.
    assert_eq!(
        lines(&mut breaking("  a   b\tc\r\nd  ", &font), ten),
        ["  a   b c", "d"]
    );
    assert_eq!(
        lines(&mut breaking("abcdefghi    jkl", &font), ten),
        ["abcdefghi", "jkl"]
    );
    // An indented word that has to be broken starts after its indentation;
    // one that fits a line moves to the next whole.
    assert_eq!(
        lines(&mut breaking("    abcdefghijklmno", &font), ten),
        ["    abcdef", "ghijklmno"]
    );
    assert_eq!(
        lines(&mut breaking("    abcdefgh", &font), ten),
        ["abcdefgh"]
    );
    let mut moved = breaking("    abcdefgh", &font);
    lines(&mut moved, ten);
    assert_eq!(moved.bounds().height, SIZE * 1.5, "no empty line before it");
    // A line or paragraph separator is a space too, not a missing glyph.
    assert_eq!(
        lines(&mut breaking("ab\u{2028}cd\u{2029}ef", &font), ten),
        ["ab cd ef"]
    );
    // Blank text draws nothing and is a line high.
    let mut blank = breaking("   ", &font);
    assert!(lines(&mut blank, ten).is_empty());
    assert_eq!(blank.bounds().height, SIZE * 1.5);
}

/// `mono` with emoji from a fallback font.
fn with_emoji() -> Arc<Font> {
    let mono = include_bytes!("../../../demo/assets/CascadiaCode.ttf");
    let emoji = face(include_bytes!("../../../demo/assets/NotoEmoji-Regular.ttf"));
    Arc::new(Font::from_slice(mono).expect("font").with_fallback(emoji))
}

/// Check that `text` in a label `width` wide is drawn whole: every character
/// but whitespace is in a line, in order, and no line is wider than the label
/// but a single character (with accents that add nothing to its width).
fn assert_all_drawn(text: &str, font: &Arc<Font>, width: f64) {
    let mut label = breaking(text, font).with_enforce_integer_bounds(false);
    let got = lines(&mut label, width);
    let ink = |s: &str| s.split_whitespace().collect::<String>();
    assert_eq!(ink(&got.concat()), ink(text), "in {width}");
    for line in &got {
        let w = measure_advance(font, line, SIZE);
        let first = line.chars().next().expect("a drawn line").to_string();
        assert!(
            w <= width || w <= measure_advance(font, &first, SIZE),
            "{line:?} is {w} wide in {width}"
        );
    }
}

#[test]
fn what_reads_as_one_character_is_broken_only_where_it_has_no_room() {
    let clusters = [
        "e\u{301}",
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
        "\u{1F1EB}\u{1F1F7}",
        "\u{1F44D}\u{1F3FD}",
        "\u{5E9}\u{5C1}",
        "\u{995}\u{9BF}",
    ];
    for font in [mono(), kerned(), with_emoji()] {
        for cluster in clusters {
            let text = cluster.repeat(3);
            let room = measure_advance(&font, cluster, SIZE);
            let mut label = breaking(&text, &font).with_enforce_integer_bounds(false);
            assert_eq!(lines(&mut label, room), [cluster; 3], "in {room}");
            for narrow in [0.01, 3.0, room * 0.5, room - 0.1] {
                assert_all_drawn(&text, &font, narrow);
            }
        }
        // An accent stays on its letter, however narrow the label is.
        let mut label = breaking("ae\u{301}z", &font).with_enforce_integer_bounds(false);
        assert_eq!(lines(&mut label, 1.0), ["a", "e\u{301}", "z"]);
    }
}

#[test]
fn characters_joined_to_the_one_before_do_not_keep_text_from_breaking() {
    let text = "echo hello, good morning; ls -l /srv/data";
    let joining = [
        "\u{200D}",
        "\u{200C}",
        "\u{1F3FD}",
        "\u{1161}",
        "\u{11A8}",
        "\u{20DD}",
        "\u{FF9E}",
        "\u{903}",
        "\u{E0061}",
        "\u{301}",
        "\u{FE0F}",
    ];
    for font in [mono(), kerned(), with_emoji()] {
        for joiner in joining {
            let glued: String = text
                .chars()
                .flat_map(|c| [c.to_string(), joiner.into()])
                .collect();
            for width in [30.0, 197.0] {
                assert_all_drawn(&glued, &font, width);
                assert_all_drawn(&format!("a{} bc", joiner.repeat(60)), &font, width);
            }
        }
    }
    // A joiner between letters does not make one character of them.
    let two = measure_advance(&mono(), "ab", SIZE);
    let mut label = breaking("ab\u{200D}cd", &mono()).with_enforce_integer_bounds(false);
    assert_eq!(lines(&mut label, two), ["ab\u{200D}", "cd"]);
    // All of it is seen, not only what the first line has room for.
    let font = mono();
    let glued = text.replace("", "\u{200D}");
    let first = measure_advance(&font, "echo hello, good morning", SIZE);
    let got = lines(&mut breaking(&glued, &font), first.ceil());
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[1].contains('/'));
}

#[test]
fn every_character_of_any_text_is_in_a_line_of_the_label() {
    let parts = [
        "a",
        "W",
        "/",
        "-",
        " ",
        "  ",
        "ffi",
        "\n",
        "\t",
        "\u{200D}",
        "\u{200D}",
        "\u{200B}",
        "\u{301}",
        "\u{20DD}",
        "\u{489}",
        "\u{1F3FD}",
        "\u{1F468}",
        "\u{1F1EB}",
        "\u{2764}",
        "\u{FE0F}",
        "\u{1100}",
        "\u{1161}",
        "\u{FF76}",
        "\u{FF9E}",
        "\u{915}",
        "\u{903}",
        "\u{94D}",
        "\u{5D0}",
        "\u{5C1}",
        "\u{627}",
        "\u{644}",
        "\u{E01}",
        "\u{E33}",
        "\u{E48}",
        "\u{E0061}",
        "\u{65E5}",
        "\u{600}",
    ];
    // A small xorshift generator: the same texts every run.
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for font in [mono(), kerned(), with_emoji()] {
        for _ in 0..700 {
            let len = 1 + below(40);
            let text: String = (0..len).map(|_| parts[below(parts.len())]).collect();
            let width = [0.3, 5.5, 14.0, 33.3, 90.0, 197.0][below(6)];
            assert_all_drawn(&text, &font, width);
        }
    }
}

#[test]
fn the_height_measured_is_that_of_the_lines_drawn() {
    let font = kerned();
    let text =
        "curl  -o out.bin https://example.org/AVA/To/a/rather/long/address?with=query\n\n#end";
    for (align, spacing) in [
        (LabelAlign::Left, 1.0),
        (LabelAlign::Center, 1.5),
        (LabelAlign::Right, 1.2),
    ] {
        for width in [60.4, 60.6, 99.5, 142.25, 700.0] {
            let mut label = breaking(text, &font)
                .with_align(align)
                .with_line_spacing(spacing);
            let measured = label.measure_min_height(width);
            // A parent rounds the label's bounds to whole pixels.
            let used = label.layout(Size::new(width, 1.0e6));
            let w = used.width.round();
            label.set_bounds(Rect::new(0.0, 0.0, w, used.height));
            assert_eq!(measured, used.height);
            let mut ctx = PaintRecorder::with_real_fonts();
            label.paint(&mut ctx);
            for (line, x, _) in &ctx.texts {
                let line_w = measure_advance(&font, line, SIZE);
                assert!(
                    *x >= 0.0 && x + line_w <= w + 1e-9,
                    "{line:?} at {x} in {w}"
                );
                match align {
                    LabelAlign::Left => assert_eq!(*x, 0.0),
                    LabelAlign::Center => assert_eq!(*x, (w - line_w) * 0.5),
                    LabelAlign::Right => assert_eq!(*x, w - line_w),
                }
            }
            // The blank line has its height and is not drawn.
            let (top, bottom) = (ctx.texts[0].2, ctx.texts[ctx.texts.len() - 1].2);
            let line_h = SIZE * 1.5;
            let gaps = ctx.texts.len() as f64;
            assert!((top - bottom - gaps * spacing * line_h).abs() < 1e-6);
            assert!((used.height - line_h - gaps * spacing * line_h).abs() < 1e-6);
        }
    }
}

#[test]
fn the_lines_follow_a_small_change_of_width_and_of_letter_spacing() {
    let font = kerned();
    let word = "abcdefghijklmnopqrstuvwxyz".repeat(4);
    let mut label = breaking(&word, &font).with_enforce_integer_bounds(false);
    for width in [100.0, 99.4, 98.8, 98.2, 97.6, 130.0] {
        let fresh = &mut breaking(&word, &font).with_enforce_integer_bounds(false);
        assert_eq!(lines(&mut label, width), lines(fresh, width));
    }
    let before = lines(&mut label, 130.0);
    set_interval(0.1);
    let spaced = lines(&mut label, 130.0);
    set_interval(0.0);
    assert!(spaced.len() > before.len());
    assert_eq!(lines(&mut label, 130.0), before);
}

/// The pixels of `label` painted through its cached bitmap.
fn pixels(label: &mut Label, width: f64) -> Vec<u8> {
    let used = label.layout(Size::new(width, 1.0e6));
    label.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    let mut fb = Framebuffer::new(200, 200);
    let mut ctx = GfxCtx::new(&mut fb);
    ctx.clear(Color::white());
    paint_subtree(label, &mut ctx);
    drop(ctx);
    fb.pixels().to_vec()
}

#[test]
fn turning_the_option_on_repaints_a_cached_label() {
    let font = kerned();
    let word = "/usr/share/some/long/path/name.txt";
    let mut label = Label::new(word, Arc::clone(&font))
        .with_font_size(SIZE)
        .with_wrap(true);
    let cut = pixels(&mut label, 90.0);
    label.set_break_long_words(true);
    let whole = pixels(&mut label, 90.0);
    assert_ne!(whole, cut);
    assert_eq!(whole, pixels(&mut breaking(word, &font), 90.0));
}

#[test]
fn a_height_asked_for_between_layouts_is_for_the_width_and_text_asked_about() {
    let font = kerned();
    let word = "/srv/data/a-rather-long-name".repeat(3);
    let fresh = |text: &str, width: f64| breaking(text, &font).measure_min_height(width);
    let mut label = breaking(&word, &font);
    label.layout(Size::new(100.0, 1.0e6));
    assert_eq!(label.measure_min_height(100.0), fresh(&word, 100.0));
    assert!(fresh(&word, 60.0) > fresh(&word, 100.0));
    assert_eq!(label.measure_min_height(60.0), fresh(&word, 60.0));
    let longer = word.repeat(2);
    label.set_text(longer.as_str());
    assert!(fresh(&longer, 100.0) > fresh(&word, 100.0));
    assert_eq!(label.measure_min_height(100.0), fresh(&longer, 100.0));
}

#[test]
fn a_very_long_word_is_measured_a_few_times_over_not_once_per_character() {
    let word = "/AVA.To-Wave_17".repeat(1400);
    let mixed = format!("{}{}", "\u{5D0}b\u{627}c".repeat(2500), "/x-y".repeat(2500));
    // A letter with thousands of marks, each as wide as a letter, and text
    // with a joiner after every letter.
    let marks = format!("a{}", "\u{FF9E}".repeat(7000));
    let joined = "a\u{200D}".repeat(5000);
    for font in [mono(), kerned()] {
        for text in [&word, &mixed, &marks, &joined] {
            for width in [3.0, 90.0, 600.0] {
                let mut label = breaking(text, &font);
                let (_, measured) = record_pen_hints(|| label.layout(Size::new(width, 1.0e6)));
                let bytes: usize = measured.iter().map(|(t, _)| t.len()).sum();
                assert!(
                    bytes <= text.len() * 6,
                    "{bytes} bytes measured for {} at {width}",
                    text.len()
                );
            }
        }
    }
}

#[test]
fn text_set_while_the_label_has_no_room_shows_when_it_has_again() {
    for breaking in [false, true] {
        let mut label = Label::new("the text before", mono())
            .with_wrap(true)
            .with_break_long_words(breaking);
        assert_eq!(lines(&mut label, 400.0), ["the text before"]);
        label.set_text("another");
        label.layout(Size::new(0.0, 1.0e6));
        assert_eq!(lines(&mut label, 400.0), ["another"], "breaking {breaking}");
    }
}

#[test]
fn only_a_changed_paragraph_is_cut_again() {
    for font in [mono(), kerned()] {
        let path = |n: usize| format!("open /srv/data/{n}/AVA.To/some-long-directory/{n}.gz\n");
        let mut text: String = (0..40).map(path).collect();
        let mut label = breaking(&text, &font);
        label.layout(Size::new(120.0, 1.0e6));
        let cost = |label: &mut Label, text: &str| {
            label.set_text(text);
            let before = shaping_count();
            label.layout(Size::new(120.0, 1.0e6));
            shaping_count() - before
        };
        let one = cost(&mut breaking("", &font), &path(40));
        text.push_str(&path(41));
        assert!(cost(&mut label, &text) <= one, "{one}");
        // The lines are those of a label that is cut whole.
        let got = drawn(&mut label, 120.0);
        clear_break_cache();
        assert_eq!(got, drawn(&mut breaking(&text, &font), 120.0));
    }
}
