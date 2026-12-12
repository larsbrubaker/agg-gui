//! Tests of the per-thread cache of rows measured whole (`run_cache.rs`): it
//! stays inside its bounds however many rows go through it, drops the rows
//! asked about least recently rather than all of them, and keeps long rows
//! apart, so the rows a frame asks about are shaped once.

use super::*;

fn font() -> Font {
    crate::fonts::standard_ui_font()
}

/// Ask about `text` once; whether it was shaped for it.
fn ask(font: &Font, text: &str) -> bool {
    let before = short_shapings();
    with_short_run(font, 14.0, text, |r| r.run.x.len());
    short_shapings() > before
}

#[test]
fn twenty_thousand_one_row_texts_stay_inside_the_bounds() {
    let font = font();
    for i in 0..20_000 {
        ask(&font, &format!("row {i}"));
        let (rows, bytes) = short_rows_kept();
        assert!(rows <= MAX_ROWS, "{rows} rows kept after {i}");
        assert!(bytes <= MAX_BYTES, "{bytes} bytes kept after {i}");
    }
    let (rows, bytes) = short_rows_kept();
    assert!(rows > MAX_ROWS / 2, "{rows} rows kept: the cache is used");
    // Every row holds its text, its pens and the overhead.
    assert!(
        bytes >= rows * (ENTRY_OVERHEAD + 9 * 3),
        "{bytes} for {rows}"
    );
}

#[test]
fn a_row_asked_about_all_along_is_never_shaped_again() {
    let font = font();
    let caret_row = "let the caret sit here = 42; // AV To";
    ask(&font, caret_row);
    for i in 0..3 * MAX_ROWS {
        ask(&font, &format!("scrolled past {i}"));
        assert!(!ask(&font, caret_row), "shaped again after {i} rows");
    }
}

#[test]
fn long_rows_asked_about_in_turn_are_each_shaped_once() {
    let font = font();
    let a = "AV To Wa fi ".repeat(LARGE_ROW / 12 + 1);
    let b = format!("{a}b");
    let c = format!("{a}c");
    assert!(ask(&font, &a) && ask(&font, &b) && ask(&font, &c));
    for i in 0..10 {
        for t in [&a, &b, &c] {
            assert!(!ask(&font, t), "shaped again in turn {i}");
        }
        // Short rows going through do not push them out.
        for j in 0..MAX_ROWS / 8 {
            ask(&font, &format!("{i} {j}"));
        }
    }
}

#[test]
fn the_long_rows_kept_are_bounded_and_the_newest_stays() {
    let font = font();
    let base = "AV To Wa fi ".repeat(LARGE_ROW / 12 + 1);
    let rows: Vec<String> = (0..LARGE_SLOTS + 3).map(|i| format!("{base}{i}")).collect();
    for r in &rows {
        assert!(ask(&font, r));
        assert!(!ask(&font, r), "the newest stays");
    }
    let kept = RUNS.with(|c| c.borrow().large.len());
    assert_eq!(kept, LARGE_SLOTS);
    // The oldest went first.
    assert!(ask(&font, &rows[0]));
    assert!(!ask(&font, &rows[rows.len() - 1]));
}
