//! Wall-clock cost of a typed character in a `TextArea` with caret
//! suggestions attached (`text_area/suggestions.rs`), against the same area
//! without them, over texts of 1, 10 and 100 MB. A typed character asks the
//! provider at the caret, so what the area does to hand it the text (and to
//! remember the query) is paid on every keystroke; this report shows whether
//! that grows with the document. Three cases per size: no controller, a
//! controller whose provider answers nothing (the list stays closed: most
//! keystrokes in a note editor), and one that answers a row for every
//! keystroke (the list stays open and refilters). Only the key event is
//! timed, not the frame after it; `text_area_large_file_timing.rs` times
//! frames. Ignored by default (it measures, it does not assert); run it in
//! release:
//!
//! ```text
//! cargo test -p agg-gui --release --test text_area_suggestion_timing -- --ignored --nocapture
//! ```
//!
//! `TA_BENCH_MB=1,10` limits the sizes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agg_gui::widgets::{TextSuggestion, TextSuggestionController, TextSuggestionList};
use agg_gui::{Event, Font, Key, Modifiers, Rect, Size, TextArea, Widget};

const FONT_BYTES: &[u8] = include_bytes!("../../demo/assets/CascadiaCode.ttf");
const WIDTH: f64 = 800.0;
const HEIGHT: f64 = 600.0;
const KEYS: usize = 40;

/// Source-like text of at least `megabytes` MB, about 60-byte lines.
fn document(megabytes: usize) -> String {
    let target = megabytes * 1024 * 1024;
    let mut out = String::with_capacity(target + 4096);
    let mut i = 0usize;
    while out.len() < target {
        out.push_str(&format!(
            "    let value_{i} = compute(alpha, {i}); // note\n"
        ));
        i += 1;
    }
    out
}

/// A provider that reads only the word before the caret, as a real one does,
/// and answers one row (`answer`) or nothing.
fn provider(answer: bool) -> impl FnMut(&str, usize) -> TextSuggestionList {
    move |text: &str, caret: usize| {
        let start = text[..caret]
            .bytes()
            .rev()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        if !answer || start == 0 {
            return TextSuggestionList::empty();
        }
        TextSuggestionList::new(caret - start, start, vec![TextSuggestion::new("xylophone")])
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// Mean and max ms of `KEYS` typed characters at the end of `text`.
fn time_typing(text: &str, controller: Option<TextSuggestionController>) -> (f64, f64) {
    agg_gui::widget::set_current_viewport(Size::new(WIDTH, HEIGHT));
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let mut area = TextArea::new(font).with_text(text);
    if let Some(c) = controller {
        area = area.with_text_suggestions(c);
    }
    area.set_bounds(Rect::new(0.0, 0.0, WIDTH, HEIGHT));
    area.layout(Size::new(WIDTH, HEIGHT));
    area.on_event(&Event::FocusGained);
    // A space first, so every case starts a fresh word.
    area.on_event(&Event::KeyDown {
        key: Key::Char(' '),
        modifiers: Modifiers::default(),
    });
    area.layout(Size::new(WIDTH, HEIGHT));
    let mut samples = Vec::with_capacity(KEYS);
    for _ in 0..KEYS {
        let t = Instant::now();
        area.on_event(&Event::KeyDown {
            key: Key::Char('x'),
            modifiers: Modifiers::default(),
        });
        samples.push(t.elapsed());
        // The layout between keys is the frame's, not the keystroke's.
        area.layout(Size::new(WIDTH, HEIGHT));
    }
    let sum: Duration = samples.iter().sum();
    let max = samples.iter().copied().max().unwrap_or_default();
    (ms(sum) / KEYS as f64, ms(max))
}

#[test]
#[ignore = "timing report; run in release with --ignored --nocapture"]
fn suggestion_keystroke_timing_report() {
    let sizes: Vec<usize> = std::env::var("TA_BENCH_MB")
        .ok()
        .map(|s| s.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 10, 100]);
    for &mb in &sizes {
        let text = document(mb);
        let none = time_typing(&text, None);
        let empty = time_typing(&text, Some(TextSuggestionController::new(provider(false))));
        let open = time_typing(&text, Some(TextSuggestionController::new(provider(true))));
        println!(
            "{mb:>4} MB | no controller {:>8.3} (max {:>8.3}) | provider answers nothing \
             {:>8.3} (max {:>8.3}) | provider answers a row {:>8.3} (max {:>8.3})  [ms per key event]",
            none.0, none.1, empty.0, empty.1, open.0, open.1
        );
    }
}
