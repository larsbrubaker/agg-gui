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
//!
//! `TA_BENCH_MB=10,100` runs the megabyte report instead
//! ([`megabyte_file_timing_report`]): Notewell's editor setup over texts of
//! that many megabytes, of the kinds in `TA_BENCH_KINDS` (default
//! `code,json,log`: source of about 60-byte lines, a few minified JSON lines
//! of 2 MB each, a server log), wrap on and off (`TA_BENCH_WRAP=on|off` for
//! one). Each case reports open, the first frame, a keystroke and its frame
//! split into event, layout and paint at the caret `with_text` leaves (the
//! end of the text; "key top" in reports before the start case was added),
//! at the start after Ctrl+Home, the middle and the end, PageDown from the
//! start, Ctrl+End, PageUp, select all and copy, a click placing the caret, and the
//! process's working set after opening and after 50 keystrokes (run one case
//! per process to read the peak). Notewell's `large_file_timing.rs` times the
//! same file sizes through the whole app, from disk. Choose the cases with
//! the variables above: the large sizes take minutes each.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agg_gui::widget::paint_subtree;
use agg_gui::{
    Color, Event, Font, Framebuffer, GfxCtx, Key, Modifiers, MouseButton, Point, Size,
    StatefulHighlighter, TextArea, TextAreaScrollInfo, Widget,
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
    if std::env::var_os("TA_BENCH_MB").is_some() {
        return;
    }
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

// ---- megabyte texts ---------------------------------------------------------

/// A text of `kind` (`code`, `json` or `log`) of at least `megabytes` MB.
fn sized_document(kind: &str, megabytes: usize) -> String {
    let target = megabytes * 1024 * 1024;
    let mut out = String::with_capacity(target + (4 << 20));
    let mut i = 0usize;
    while out.len() < target {
        match kind {
            "json" => push_json_line(&mut out, i, 2 * 1024 * 1024),
            "log" => push_log_line(&mut out, i),
            _ => push_code_line(&mut out, i),
        }
        i += 1;
    }
    out
}

/// One line of Rust-like source, about 60 bytes on average.
fn push_code_line(out: &mut String, i: usize) {
    use std::fmt::Write;
    let indent = "    ".repeat(i % 3);
    let _ = match i % 37 {
        0 => writeln!(out, "{indent}/* a block comment that"),
        1 => writeln!(out, "{indent}   ends on the next line */"),
        5 | 17 | 29 => writeln!(out),
        11 => writeln!(
            out,
            "{indent}fn function_{i}(alpha: u32, beta: &str) -> usize {{"
        ),
        13 => writeln!(out, "{indent}}}"),
        _ => writeln!(out, "{indent}let value_{i} = compute(alpha, {i}); // note"),
    };
}

/// One line of minified JSON of about `bytes` bytes: an array of records.
fn push_json_line(out: &mut String, i: usize, bytes: usize) {
    use std::fmt::Write;
    let end = out.len() + bytes;
    out.push('[');
    let mut n = 0;
    while out.len() < end {
        if n > 0 {
            out.push(',');
        }
        let id = i * 100_000 + n;
        let _ = write!(
            out,
            "{{\"id\":{id},\"name\":\"item {id}\",\"tags\":[\"a\",\"b{}\"],\"value\":{}.5,\
             \"nested\":{{\"x\":{},\"y\":true}}}}",
            n % 7,
            n % 1000,
            n % 13
        );
        n += 1;
    }
    out.push_str("]\n");
}

/// One line of a web server's log, about 100 bytes.
fn push_log_line(out: &mut String, i: usize) {
    use std::fmt::Write;
    let level = if i.is_multiple_of(50) {
        "ERROR"
    } else {
        "INFO "
    };
    let (h, m, s, frac) = (i / 3_600_000 % 24, i / 60_000 % 60, i / 1000 % 60, i % 1000);
    let _ = writeln!(
        out,
        "2026-12-10 {h:02}:{m:02}:{s:02}.{frac:03} {level} [worker-{:02}] GET /api/items/{} 200 {}ms \
         req={:08x}",
        i % 16,
        i * 7 % 100_000,
        i % 97,
        i.wrapping_mul(2_654_435_761) & 0xffff_ffff
    );
}

/// The process's working set and peak working set in MB, as the OS reports
/// them (`None` where neither PowerShell nor `/proc` answers).
fn working_set_mb() -> Option<(f64, f64)> {
    let mb = |bytes: f64| bytes / (1024.0 * 1024.0);
    if cfg!(windows) {
        let script = format!(
            "$p = Get-Process -Id {}; \"$($p.WorkingSet64) $($p.PeakWorkingSet64)\"",
            std::process::id()
        );
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        let mut parts = text.split_whitespace().map(|v| v.parse::<f64>().ok());
        Some((mb(parts.next()??), mb(parts.next()??)))
    } else {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let field = |name: &str| {
            status
                .lines()
                .find(|l| l.starts_with(name))?
                .split_whitespace()
                .nth(1)?
                .parse::<f64>()
                .ok()
        };
        Some((mb(field("VmRSS:")? * 1024.0), mb(field("VmHWM:")? * 1024.0)))
    }
}

fn memory_text() -> String {
    working_set_mb().map_or_else(
        || "n/a".to_owned(),
        |(ws, peak)| format!("{ws:.0} MB (peak {peak:.0} MB)"),
    )
}

fn key_mods(area: &mut TextArea, key: Key, modifiers: Modifiers) {
    area.on_event(&Event::KeyDown { key, modifiers });
}

/// A left-button press and release at `pos`, in the area's coordinates.
fn click(area: &mut TextArea, pos: Point) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    area.on_event(&Event::MouseDown {
        pos,
        button,
        modifiers,
    });
    area.on_event(&Event::MouseUp {
        pos,
        button,
        modifiers,
    });
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

/// `reps` keystrokes, each with its frame: mean event, layout and paint ms.
fn type_split(area: &mut TextArea, fb: &mut Framebuffer, reps: usize) -> (f64, f64, f64) {
    let (mut ev, mut lay, mut pnt) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..reps {
        let c = if i % 5 == 4 { ' ' } else { 'x' };
        let t = Instant::now();
        key(area, Key::Char(c));
        let t1 = Instant::now();
        area.layout(Size::new(WIDTH, HEIGHT));
        let t2 = Instant::now();
        {
            let mut ctx = GfxCtx::new(fb);
            paint_subtree(area, &mut ctx);
        }
        let t3 = Instant::now();
        ev.push(t1 - t);
        lay.push(t2 - t1);
        pnt.push(t3 - t2);
    }
    (stats(&ev).0, stats(&lay).0, stats(&pnt).0)
}

fn split_text((ev, lay, pnt): (f64, f64, f64)) -> String {
    format!(
        "{:.1} ms [event {ev:.1}, layout {lay:.1}, paint {pnt:.1}]",
        ev + lay + pnt
    )
}

/// Put the caret at the start of the line holding byte `at`, and frame.
fn caret_to_line_of(area: &mut TextArea, fb: &mut Framebuffer, at: usize) {
    let state = area.edit_state();
    {
        let mut st = state.borrow_mut();
        let at = at.min(st.text.len());
        let start = st.text[..at].rfind('\n').map_or(0, |p| p + 1);
        st.cursor = start;
        st.anchor = start;
    }
    frame(area, fb);
    frame(area, fb);
}

fn run_sized(kind: &str, megabytes: usize, wrap: bool) {
    let text = sized_document(kind, megabytes);
    let (len, lines) = (text.len(), text.matches('\n').count() + 1);
    let t_open = Instant::now();
    let history = TextArea::new(font()).with_text(text).history();
    let mut area = configure(TextArea::new(font()).with_history(history), wrap, true);
    let open = t_open.elapsed();
    let mut fb = Framebuffer::new(WIDTH as u32, HEIGHT as u32);
    let t = Instant::now();
    area.layout(Size::new(WIDTH, HEIGHT));
    let first_layout = t.elapsed();
    let t = Instant::now();
    {
        let mut ctx = GfxCtx::new(&mut fb);
        paint_subtree(&mut area, &mut ctx);
    }
    let first_paint = t.elapsed();
    let mem_open = memory_text();
    area.on_event(&Event::FocusGained);
    frame(&mut area, &mut fb);

    // A slow text types fewer keys, so a case still ends in minutes.
    let probe = type_split(&mut area, &mut fb, 1);
    let reps = if probe.0 + probe.1 + probe.2 > 400.0 {
        2
    } else {
        5
    };
    // `with_text` leaves the caret at the end of the text, so these keys type
    // there; the name says so (it was "key top" before the true start case).
    let open_caret = type_split(&mut area, &mut fb, reps);
    // The true start of the file: Ctrl+Home, then keys there, then pages down
    // from it (into rows no frame has shown yet).
    key_mods(&mut area, Key::Home, ctrl());
    frame(&mut area, &mut fb);
    let start = type_split(&mut area, &mut fb, reps);
    let mut pages_down = Vec::new();
    for _ in 0..reps {
        let t = Instant::now();
        key(&mut area, Key::PageDown);
        frame(&mut area, &mut fb);
        pages_down.push(t.elapsed());
    }
    caret_to_line_of(&mut area, &mut fb, len / 2);
    let mid = type_split(&mut area, &mut fb, reps);
    let t = Instant::now();
    key_mods(&mut area, Key::End, ctrl());
    frame(&mut area, &mut fb);
    let ctrl_end = t.elapsed();
    let end = type_split(&mut area, &mut fb, reps);
    let mut pages = Vec::new();
    for _ in 0..reps {
        let t = Instant::now();
        key(&mut area, Key::PageUp);
        frame(&mut area, &mut fb);
        pages.push(t.elapsed());
    }
    let typed = 1 + 4 * reps;
    type_split(&mut area, &mut fb, 50usize.saturating_sub(typed));
    let mem_typed = memory_text();
    let t = Instant::now();
    key_mods(&mut area, Key::Char('a'), ctrl());
    frame(&mut area, &mut fb);
    let select_all = t.elapsed();
    let t = Instant::now();
    key_mods(&mut area, Key::Char('c'), ctrl());
    frame(&mut area, &mut fb);
    let copy = t.elapsed();
    // Click to place the caret in the middle of the view (a press and a
    // release at the same point), twice: on the selected text and again.
    let at = Point::new(WIDTH * 0.6, HEIGHT * 0.5);
    let mut clicks = Vec::new();
    for _ in 0..2 {
        let t = Instant::now();
        click(&mut area, at);
        frame(&mut area, &mut fb);
        clicks.push(t.elapsed());
    }
    println!(
        "{kind} {megabytes} MB ({len} bytes, {lines} lines) wrap {wrap}\n\
         \x20 open {:.0} ms, first layout {:.0} ms, first paint {:.1} ms, memory after open {mem_open}\n\
         \x20 key at open caret (end) {}\n  key start {}\n  key mid {}\n  key end {}\n\
         \x20 PageDown from start {:.1} ms, Ctrl+End {:.1} ms, PageUp {:.1} ms, select all {:.1} ms, \
         copy {:.1} ms, click {:.1} ms, memory after 50 keys {mem_typed}",
        ms(open),
        ms(first_layout),
        ms(first_paint),
        split_text(open_caret),
        split_text(start),
        split_text(mid),
        split_text(end),
        stats(&pages_down).0,
        ms(ctrl_end),
        stats(&pages).0,
        ms(select_all),
        ms(copy),
        stats(&clicks).0,
    );
}

#[test]
#[ignore = "timing report; run in release with --ignored --nocapture"]
fn megabyte_file_timing_report() {
    let Ok(sizes) = std::env::var("TA_BENCH_MB") else {
        return;
    };
    let sizes: Vec<usize> = sizes
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    let kinds = std::env::var("TA_BENCH_KINDS").unwrap_or_else(|_| "code,json,log".to_owned());
    let wraps: Vec<bool> = match std::env::var("TA_BENCH_WRAP").as_deref() {
        Ok("on") => vec![true],
        Ok("off") => vec![false],
        _ => vec![true, false],
    };
    for &mb in &sizes {
        for kind in kinds.split(',') {
            for &wrap in &wraps {
                run_sized(kind.trim(), mb, wrap);
            }
        }
    }
}
