//! Tests of `grid/lines.rs`.

use std::cell::Cell;

use super::{sheet_rows, Sparse};
use crate::grid::{lines_between, lines_in, LineSizes, LineSpan, UniformLines};

fn uniform(count: usize, size: f64) -> UniformLines {
    UniformLines { count, size }
}

fn numbers(spans: impl Iterator<Item = LineSpan>) -> Vec<usize> {
    spans.map(|s| s.line).collect()
}

/// What must hold for any axis, asked line by line.
fn check<L: LineSizes + ?Sized>(lines: &L) {
    let count = lines.count();
    let mut start = 0.0;
    let sized: Vec<usize> = (0..count).filter(|&l| lines.size(l) > 0.0).collect();
    for line in 0..count {
        assert_eq!(lines.start(line), start, "start of {line}");
        let size = lines.size(line);
        if size > 0.0 {
            let span = LineSpan { line, start, size };
            assert_eq!(lines.at(start), Some(line), "a line owns its start");
            assert_eq!(lines.at((start + size).next_down()), Some(line));
            assert_eq!(lines.span_at(start + size / 2.0), Some(span));
        }
        assert_eq!(
            lines.next_sized(line),
            sized.iter().copied().find(|&l| l >= line)
        );
        assert_eq!(
            lines.prev_sized(line),
            sized.iter().copied().rfind(|&l| l <= line)
        );
        start += size;
    }
    assert_eq!(lines.total(), start);
    assert_eq!(lines.at(start), None, "the end belongs to no line");
    assert_eq!(lines.at(-0.001), None);
    assert_eq!(lines.at(f64::NAN), None);
    assert_eq!(lines.at(f64::INFINITY), None);
    for past in [count, count + 5, usize::MAX] {
        assert_eq!(lines.start(past), start);
        assert_eq!(lines.size(past), 0.0);
        assert_eq!(lines.next_sized(past), None);
        assert_eq!(lines.prev_sized(past), sized.last().copied());
    }
    assert_eq!(numbers(lines_in(lines, f64::MIN, f64::MAX)), sized);
    assert_eq!(numbers(lines_between(lines, 0..usize::MAX)), sized);
}

#[test]
fn every_kind_of_axis_keeps_the_rules() {
    let as_object: &dyn LineSizes = &uniform(7, 20.0);
    check(as_object);
    check(&uniform(1, 0.25));
    check(&uniform(0, 20.0));
    check(&uniform(5, 0.0));
    check(&uniform(5, -3.0));
    for sizes in [
        vec![],
        vec![10.0, 30.0, 20.0],
        vec![0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 5.0, 0.0],
        vec![0.0, 0.0],
        vec![10.0, -4.0, 5.0],
    ] {
        check(&sizes[..]);
        check(&Required(sizes));
    }
    check(&Sparse::new(0, 20.0, []));
    check(&Sparse::new(30, 20.0, []));
    check(&Sparse::new(
        30,
        20.0,
        [(0, 0.0), (1, 0.0), (7, 45.0), (8, 0.0)],
    ));
    check(&Sparse::new(30, 20.0, (20..30).map(|l| (l, 0.0))));
}

/// Sizes answering only what [`LineSizes`] requires, so the trait's own
/// answers to the rest are the ones checked.
struct Required(Vec<f64>);

impl LineSizes for Required {
    fn count(&self) -> usize {
        self.0[..].count()
    }
    fn start(&self, line: usize) -> f64 {
        self.0[..].start(line)
    }
    fn size(&self, line: usize) -> f64 {
        self.0[..].size(line)
    }
    fn at(&self, pos: f64) -> Option<usize> {
        self.0[..].at(pos)
    }
}

/// Sizes that do not add up exactly: a line's start is still its own, however
/// far down.
#[test]
fn uneven_uniform_sizes_agree_with_their_starts() {
    for size in [18.3, 0.1, 1.0 / 3.0, 21.7] {
        let lines = uniform(1_000_000, size);
        for line in (0..1_000).chain(500_000..501_000).chain(999_000..1_000_000) {
            assert_eq!(lines.at(lines.start(line)), Some(line));
            assert_eq!(
                lines.at(lines.start(line + 1).next_down()),
                Some(line),
                "size {size}"
            );
        }
    }
}

#[test]
fn span_edges_take_no_line_that_only_touches_them() {
    let sizes = [10.0, 30.0, 0.0, 20.0, 40.0];
    let lines = &sizes[..];
    let within = |from, to| numbers(lines_in(lines, from, to));
    assert_eq!(within(0.0, 10.0), [0]);
    assert_eq!(within(0.0, 10.1), [0, 1]);
    assert_eq!(within(9.9, 40.0), [0, 1]);
    assert_eq!(within(10.0, 60.0), [1, 3]);
    assert_eq!(within(15.0, 16.0), [1]);
    assert_eq!(within(-50.0, 5.0), [0]);
    assert_eq!(within(99.0, 500.0), [4]);
    for (from, to) in [(100.0, 200.0), (-9.0, 0.0), (20.0, 20.0), (30.0, 20.0)] {
        assert_eq!(within(from, to), [], "{from}..{to}");
    }
    assert_eq!(within(f64::NAN, 5.0), []);
    let spans: Vec<_> = lines_in(lines, 45.0, 61.0)
        .map(|s| (s.start, s.end()))
        .collect();
    assert_eq!(spans, [(40.0, 60.0), (60.0, 100.0)]);
}

#[test]
fn lines_between_takes_the_range_whole() {
    let sizes = [10.0, 0.0, 30.0, 20.0];
    let between = |r| numbers(lines_between(&sizes[..], r));
    assert_eq!(between(0..3), [0, 2]);
    assert_eq!(between(1..2), []);
    assert_eq!(between(1..99), [2, 3]);
    assert_eq!(between(2..2), []);
    assert_eq!(between(9..12), []);
}

/// Counts how often it is asked for a sum.
struct Counted(UniformLines, Cell<usize>);

impl LineSizes for Counted {
    fn count(&self) -> usize {
        self.0.count
    }
    fn start(&self, line: usize) -> f64 {
        self.1.set(self.1.get() + 1);
        self.0.start(line)
    }
    fn size(&self, line: usize) -> f64 {
        self.0.size(line)
    }
    fn at(&self, pos: f64) -> Option<usize> {
        self.1.set(self.1.get() + 1);
        self.0.at(pos)
    }
}

/// Only the lines in view are asked about, not those before or after.
#[test]
fn a_walk_asks_only_about_its_lines() {
    let lines = Counted(uniform(1_000_000_000, 20.0), Cell::new(0));
    let found = numbers(lines_in(&lines, 1e9, 1e9 + 200.0));
    assert_eq!(found, (50_000_000..50_000_010).collect::<Vec<_>>());
    assert!(lines.1.get() <= 2 + found.len(), "asked {}", lines.1.get());
}

/// A million hidden rows are passed over in one step.
#[test]
fn a_long_hidden_run_is_one_step() {
    let rows = sheet_rows();
    assert_eq!(rows.next_sized(10), Some(1_000_000));
    assert_eq!(rows.next_sized(500_000), Some(1_000_000));
    assert_eq!(rows.prev_sized(999_999), Some(9));
    assert_eq!(rows.at(rows.start(10)), Some(1_000_000));
    // Rows 0 to 9 are 230 together.
    assert_eq!(
        numbers(lines_in(&rows, 195.0, 260.0)),
        [8, 9, 1_000_000, 1_000_001]
    );
}
