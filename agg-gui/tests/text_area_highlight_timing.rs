//! Timing of `TextArea` syntax highlighting on open and on a keystroke, for a
//! 10k-line and a 100k-line document. Ignored by default (it measures, it
//! does not assert); run it in release:
//!
//! ```text
//! cargo test -p agg-gui --release --test text_area_highlight_timing -- --ignored --nocapture
//! ```
//!
//! Each case lays out and paints the area through the production backbuffered
//! path (`paint_subtree`), then inserts one character on the top line through
//! the shared edit state and paints again. It prints the wall time of each
//! frame and the time and number of calls spent inside the highlighter, for
//! the per-row closure (`with_highlighter`) and the stateful highlighter
//! (`with_stateful_highlighter`, `text_area/stateful_highlight.rs`), so the
//! two can be compared.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agg_gui::widget::paint_subtree;
use agg_gui::{Color, Font, Framebuffer, GfxCtx, Size, StatefulHighlighter, TextArea, Widget};

const FONT_BYTES: &[u8] = include_bytes!("../../demo/assets/CascadiaCode.ttf");
const COMMENT: Color = Color::rgb(0.4, 0.5, 0.6);
const WORD: Color = Color::rgb(0.2, 0.3, 0.9);

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// Time and call count spent inside a highlighter.
#[derive(Default)]
struct Meter {
    calls: Cell<u64>,
    time: Cell<Duration>,
}

/// A small C-like tokenizer: `/* … */` comments (carried across lines when
/// `in_comment` starts true) and words of letters. Returns the spans and
/// whether the line ends inside a comment.
fn tokenize(line: &str, mut in_comment: bool) -> (Vec<(usize, usize, Color)>, bool) {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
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
            out.push((start, i, COMMENT));
        } else if line[i..].starts_with("/*") {
            in_comment = true;
            out.push((i, i + 2, COMMENT));
            i += 2;
        } else if bytes[i].is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            out.push((start, i, WORD));
        } else {
            i += 1;
        }
    }
    (out, in_comment)
}

struct Stateful(Rc<Meter>);

impl StatefulHighlighter for Stateful {
    type State = bool;
    fn highlight_line(&self, line: &str, state_in: &bool) -> (Vec<(usize, usize, Color)>, bool) {
        let t = Instant::now();
        let out = tokenize(line, *state_in);
        self.0.calls.set(self.0.calls.get() + 1);
        self.0.time.set(self.0.time.get() + t.elapsed());
        out
    }
}

fn document(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("let value{i} = compute(alpha, beta); /* note {i} */"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn frame(area: &mut TextArea, fb: &mut Framebuffer) -> Duration {
    let t = Instant::now();
    area.layout(Size::new(800.0, 600.0));
    let mut ctx = GfxCtx::new(fb);
    paint_subtree(area, &mut ctx);
    t.elapsed()
}

fn run(lines: usize, stateful: bool) {
    let meter = Rc::new(Meter::default());
    let area = TextArea::new(font()).with_text(document(lines));
    let mut area = if stateful {
        area.with_stateful_highlighter(Stateful(Rc::clone(&meter)))
    } else {
        let m = Rc::clone(&meter);
        area.with_highlighter(move |line| {
            let t = Instant::now();
            let out = tokenize(line, false).0;
            m.calls.set(m.calls.get() + 1);
            m.time.set(m.time.get() + t.elapsed());
            out
        })
    };
    let mut fb = Framebuffer::new(800, 600);
    let open = frame(&mut area, &mut fb);
    let open_calls = meter.calls.replace(0);
    let open_hl = meter.time.replace(Duration::ZERO);

    let state = area.edit_state();
    {
        let mut st = state.borrow_mut();
        st.text.insert(0, 'x');
        st.cursor = 1;
        st.anchor = 1;
        st.epoch = st.epoch.wrapping_add(1);
    }
    area.mark_dirty();
    let key = frame(&mut area, &mut fb);
    let kind = if stateful { "stateful" } else { "closure " };
    println!(
        "{kind} {lines:>6} lines | open {:>8.2} ms (highlight {:>6.3} ms, {:>5} calls) \
         | keystroke {:>8.2} ms (highlight {:>6.3} ms, {:>5} calls)",
        open.as_secs_f64() * 1e3,
        open_hl.as_secs_f64() * 1e3,
        open_calls,
        key.as_secs_f64() * 1e3,
        meter.time.get().as_secs_f64() * 1e3,
        meter.calls.get(),
    );
}

#[test]
#[ignore = "timing report; run in release with --ignored --nocapture"]
fn highlight_timing_report() {
    for lines in [10_000, 100_000] {
        run(lines, false);
        run(lines, true);
    }
}
