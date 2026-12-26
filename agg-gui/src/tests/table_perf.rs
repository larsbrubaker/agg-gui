//! `Table` timing benchmark: one pointer move over, one paint of and one
//! layout of a long table scrolled near its end, for uniform and for varying
//! row heights.
//!
//! Timing is machine-dependent, so the test is `#[ignore]`d; run it with
//! `cargo test -p agg-gui --release table_perf -- --ignored --nocapture`.
//! That only the visible rows are painted is covered by `table.rs`.

use std::time::{Duration, Instant};

use super::paint_recorder::PaintRecorder;
use super::table_fixtures::*;
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::widgets::table::TableRows;

const ITERS: usize = 201;

/// Median of [`ITERS`] timed runs of `op`, given the run's number.
fn median(mut op: impl FnMut(usize)) -> Duration {
    let mut samples: Vec<Duration> = (0..ITERS)
        .map(|i| {
            let t = Instant::now();
            op(i);
            t.elapsed()
        })
        .collect();
    samples.sort();
    samples[ITERS / 2]
}

fn measure(title: &str, rows: TableRows) {
    let end = rows.total_height() - BODY_H;
    let mut t = TableHarness::new(rows, fitted_columns());
    t.scroll_to_offset(end - 50.0);
    let visible = t.painted_rows(3);

    // Two rows in turn, so every move changes the hovered row.
    let mouse_move = median(|i| t.move_in_body(50.0, [55.0, 125.0][i % 2]));
    let mut rec = PaintRecorder::new();
    let paint_calls = median(|_| t.app.paint(&mut rec));
    let mut fb = Framebuffer::new(W as u32, (BODY_H + HEADER_H) as u32);
    let paint_pixels = median(|_| t.app.paint(&mut GfxCtx::new(&mut fb)));
    let layout = median(|_| t.layout());

    println!(
        "Table perf ({title}), rows {}..={} in view, median of {ITERS}:\n  \
         mouse move {mouse_move:?}\n  paint, recorded only {paint_calls:?}\n  \
         paint, software pixels {paint_pixels:?}\n  layout {layout:?}",
        visible[0],
        visible[visible.len() - 1],
    );
}

#[test]
#[ignore = "timing benchmark; run with --release --ignored --nocapture"]
fn table_perf_near_the_end() {
    measure("1,000,000 uniform rows", uniform(1_000_000, 20.0));
    measure("100,000 varying rows", varying(100_000));
}
