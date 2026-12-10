//! Wall-clock timing of a `TextArea` holding a large source file: opening it,
//! the first frame, a keystroke and the frame after it, Enter, and scrolling,
//! at 1k / 10k / 100k lines, word wrap on and off, for the default framed area
//! and for Notewell's editor setup (frameless, with a stateful highlighter
//! and a scroll watch). Ignored by default (it measures, it does not assert);
//! run it in release:
//!
//! ```text
//! cargo test -p agg-gui --release --test text_area_large_file_timing -- --ignored --nocapture
//! ```
//!
//! `TA_BENCH_LINES=1000,10000` limits the sizes. A case whose first frame
//! takes longer than two seconds repeats each step once instead of five
//! times, so the slow cases still finish. The deterministic per-keystroke
//! work counts live in the library tests (`text_area/incremental_wrap_tests.rs`);
//! this file is for the numbers only.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agg_gui::widget::paint_subtree;
use agg_gui::{
    Color, Event, Font, Framebuffer, GfxCtx, Key, Modifiers, Point, Size, StatefulHighlighter,
    TextArea, TextAreaScrollInfo, Widget,
};

const FONT_BYTES: &[u8] = include_bytes!("../../demo/assets/CascadiaCode.ttf");
const WIDTH: f64 = 800.0;
const HEIGHT: f64 = 600.0;

thread_local! {
    /// One font for every area, as an app holds it: a rebuilt area takes
    /// over the wrap of the one before it only for the same font.
    static FONT: Arc<Font> = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
}

fn font() -> Arc<Font> {
    FONT.with(Arc::clone)
}

/// A Rust-like source file of `lines` lines, about 60 bytes per line on
/// average, with blank lines, comments, indentation and, every 37th line, a
/// long line of 250–400 bytes that wraps at 800 px.
fn document(lines: usize) -> String {
    let mut out = String::with_capacity(lines * 64);
    for i in 0..lines {
        let indent = "    ".repeat(i % 4);
        let line = match i % 37 {
            0 => format!(
                "{indent}// {}",
                "a long explanatory comment that keeps going past the edge ".repeat(4 + i % 3)
            ),
            5 | 17 | 29 => String::new(),
            7 => format!("{indent}/* block comment {i} */"),
            11 => format!("{indent}fn function_{i}(alpha: u32, beta: &str) -> Option<usize> {{"),
            13 => format!("{indent}}}"),
            _ => format!("{indent}let value_{i} = compute(alpha, beta.len() + {i}); // note"),
        };
        out.push_str(&line);
        if i + 1 < lines {
            out.push('\n');
        }
    }
    out
}

/// A small C-like tokenizer standing in for Notewell's syntax highlighter.
struct Tokens;

impl StatefulHighlighter for Tokens {
    type State = bool;
    fn highlight_line(&self, line: &str, state_in: &bool) -> (Vec<(usize, usize, Color)>, bool) {
        let comment = Color::rgb(0.4, 0.5, 0.6);
        let word = Color::rgb(0.2, 0.3, 0.9);
        let bytes = line.as_bytes();
        let (mut out, mut i, mut in_comment) = (Vec::new(), 0, *state_in);
        while i < bytes.len() {
            if in_comment {
                let start = i;
                match line[i..].find("*/") {
                    Some(p) => {
                        i += p + 2;
                        in_comment = false;
                    }
                    None => i = bytes.len(),
                }
                out.push((start, i, comment));
            } else if line[i..].starts_with("/*") {
                in_comment = true;
                out.push((i, i + 2, comment));
                i += 2;
            } else if bytes[i].is_ascii_alphabetic() {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                out.push((start, i, word));
            } else {
                i += 1;
            }
        }
        (out, in_comment)
    }
}

fn frame(area: &mut TextArea, fb: &mut Framebuffer) -> Duration {
    let t = Instant::now();
    area.layout(Size::new(WIDTH, HEIGHT));
    let mut ctx = GfxCtx::new(fb);
    paint_subtree(area, &mut ctx);
    t.elapsed()
}

fn key(area: &mut TextArea, key: Key) {
    area.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// Mean and max of `samples` in ms.
fn stats(samples: &[Duration]) -> (f64, f64) {
    let max = samples.iter().copied().max().unwrap_or_default();
    let sum: Duration = samples.iter().sum();
    (ms(sum) / samples.len().max(1) as f64, ms(max))
}

/// The area for a case: framed by default, or set up as Notewell's editor.
fn configure(area: TextArea, wrap: bool, notewell: bool) -> TextArea {
    let area = area.with_word_wrap(wrap);
    if notewell {
        let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
        area.with_frame(false)
            .with_scroll_watch(watch)
            .with_stateful_highlighter(Tokens)
    } else {
        area
    }
}

fn run(lines: usize, wrap: bool, notewell: bool) {
    let text = document(lines);
    let t_open = Instant::now();
    let history = TextArea::new(font()).with_text(text).history();
    let mut area = configure(
        TextArea::new(font()).with_history(history.clone()),
        wrap,
        notewell,
    );
    let open = t_open.elapsed();
    let mut fb = Framebuffer::new(WIDTH as u32, HEIGHT as u32);
    let first = frame(&mut area, &mut fb);
    let reps = if first > Duration::from_secs(2) { 1 } else { 5 };

    // Caret at the end of the fourth row, then type.
    area.on_event(&Event::FocusGained);
    let state = area.edit_state();
    let caret = {
        let st = state.borrow();
        st.text.match_indices('\n').nth(3).map_or(0, |(i, _)| i)
    };
    {
        let mut st = state.borrow_mut();
        st.cursor = caret;
        st.anchor = caret;
    }
    frame(&mut area, &mut fb);
    let mut keys = Vec::new();
    let (mut ev, mut lay, mut pnt) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..reps {
        let t = Instant::now();
        key(&mut area, Key::Char('x'));
        let t1 = Instant::now();
        area.layout(Size::new(WIDTH, HEIGHT));
        let t2 = Instant::now();
        {
            let mut ctx = GfxCtx::new(&mut fb);
            paint_subtree(&mut area, &mut ctx);
        }
        let t3 = Instant::now();
        keys.push(t3 - t);
        ev.push(t1 - t);
        lay.push(t2 - t1);
        pnt.push(t3 - t2);
    }
    let mut enters = Vec::new();
    for _ in 0..reps {
        let t = Instant::now();
        key(&mut area, Key::Enter);
        frame(&mut area, &mut fb);
        enters.push(t.elapsed());
    }
    let mut scrolls = Vec::new();
    for _ in 0..(reps * 2) {
        let t = Instant::now();
        area.on_event(&Event::MouseWheel {
            pos: Point::new(WIDTH * 0.5, HEIGHT * 0.5),
            delta_y: -1.0,
            delta_x: 0.0,
            modifiers: Modifiers::default(),
        });
        frame(&mut area, &mut fb);
        scrolls.push(t.elapsed());
    }
    // Jump to the middle, then type there.
    let t = Instant::now();
    let mid = area.content_height() * 0.5;
    area.set_scroll_offset(mid);
    frame(&mut area, &mut fb);
    let jump = t.elapsed();

    // Caret at the end of the file (the view follows it), then type there.
    {
        let mut st = state.borrow_mut();
        let end = st.text.len();
        st.cursor = end;
        st.anchor = end;
    }
    frame(&mut area, &mut fb);
    let mut end_keys = Vec::new();
    for _ in 0..reps {
        let t = Instant::now();
        key(&mut area, Key::Char('z'));
        frame(&mut area, &mut fb);
        end_keys.push(t.elapsed());
    }

    // Rebuild the area on the same history, as Notewell does on a zoom step
    // or theme change: it comes back scrolled to the end.
    drop(area);
    let t = Instant::now();
    let mut area = configure(TextArea::new(font()).with_history(history), wrap, notewell);
    frame(&mut area, &mut fb);
    let rebuild = t.elapsed();

    let (k_mean, k_max) = stats(&keys);
    let (e_mean, e_max) = stats(&enters);
    let (s_mean, s_max) = stats(&scrolls);
    let kind = if notewell { "notewell" } else { "framed  " };
    println!(
        "{kind} {lines:>6} lines wrap {:<5} | open {:>8.1} | first frame {:>9.1} \
         | key {:>8.1} (max {:>8.1}) | enter {:>8.1} (max {:>8.1}) \
         | scroll {:>7.1} (max {:>7.1}) | jump {:>7.1} | key at end {:>7.1} | rebuild {:>7.1}  [ms]
    key split: event {:.2} layout {:.2} paint {:.2}",
        wrap,
        ms(open),
        ms(first),
        k_mean,
        k_max,
        e_mean,
        e_max,
        s_mean,
        s_max,
        ms(jump),
        stats(&end_keys).0,
        ms(rebuild),
        stats(&ev).0,
        stats(&lay).0,
        stats(&pnt).0,
    );
}

#[test]
#[ignore = "timing report; run in release with --ignored --nocapture"]
fn large_file_timing_report() {
    let sizes: Vec<usize> = std::env::var("TA_BENCH_LINES")
        .ok()
        .map(|s| s.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![1_000, 10_000, 100_000]);
    for &lines in &sizes {
        for wrap in [true, false] {
            for notewell in [false, true] {
                run(lines, wrap, notewell);
            }
        }
    }
}
