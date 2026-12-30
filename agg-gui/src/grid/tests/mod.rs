//! Tests of the grid arithmetic, one file for each it covers, and the axis
//! they share: a spreadsheet's, where few of very many lines have a size of
//! their own.

mod lines;
mod mirrored;
mod motion;
mod space;
mod view;

use super::LineSizes;

/// `count` lines of `default` size but for the given ones: `(line, start,
/// size)`, by line. The kind of index an app brings, using only what
/// [`LineSizes`] requires.
struct Sparse {
    count: usize,
    default: f64,
    custom: Vec<(usize, f64, f64)>,
}

impl Sparse {
    fn new(count: usize, default: f64, sizes: impl IntoIterator<Item = (usize, f64)>) -> Self {
        let mut custom = Vec::new();
        let (mut line, mut start) = (0, 0.0);
        for (at, size) in sizes {
            start += (at - line) as f64 * default;
            custom.push((at, start, size));
            start += size;
            line = at + 1;
        }
        Self {
            count,
            default,
            custom,
        }
    }

    /// The first line after the custom ones before `i`, and where it starts.
    fn after(&self, i: usize) -> (usize, f64) {
        i.checked_sub(1).map_or((0, 0.0), |i| {
            let (line, start, size) = self.custom[i];
            (line + 1, start + size)
        })
    }
}

impl LineSizes for Sparse {
    fn count(&self) -> usize {
        self.count
    }

    fn start(&self, line: usize) -> f64 {
        let line = line.min(self.count);
        let (base, start) = self.after(self.custom.partition_point(|c| c.0 < line));
        start + (line - base) as f64 * self.default
    }

    fn size(&self, line: usize) -> f64 {
        if line >= self.count {
            return 0.0;
        }
        match self.custom.binary_search_by(|c| c.0.cmp(&line)) {
            Ok(i) => self.custom[i].2,
            Err(_) => self.default,
        }
    }

    fn at(&self, pos: f64) -> Option<usize> {
        if !(pos >= 0.0 && pos < self.total()) {
            return None;
        }
        let i = self.custom.partition_point(|c| c.1 <= pos);
        if let Some(&(line, start, size)) = i.checked_sub(1).map(|i| &self.custom[i]) {
            if pos < start + size {
                return Some(line);
            }
        }
        let (base, start) = self.after(i);
        Some(base + ((pos - start) / self.default) as usize)
    }
}

/// A spreadsheet's rows: 1,048,576 of 20, row 1 of 50, rows 10 to 999,999
/// hidden.
fn sheet_rows() -> Sparse {
    let hidden = (10..1_000_000).map(|line| (line, 0.0));
    Sparse::new(1 << 20, 20.0, std::iter::once((1, 50.0)).chain(hidden))
}
