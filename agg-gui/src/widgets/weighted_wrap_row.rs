//! A small group of fixed-height cells sharing space in proportion to
//! their weights. Unlike FlowLeftRightWithWrapping, line breaks depend
//! on a minimum width per weight unit, independent of a changing label.
use crate::{DrawCtx, Event, EventResult, HAnchor, Rect, Size, Widget};

/// Wrap a short row into balanced lines, keeping the children in order.
/// A single cell can shrink below its minimum to fit the viewport.
pub struct WeightedWrapRow {
    minimum: f64,
    height: f64,
    gap: f64,
    bounds: Rect,
    cells: Vec<Box<dyn Widget>>,
    weights: Vec<f64>,
}

impl WeightedWrapRow {
    pub fn new(minimum: f64, height: f64, gap: f64) -> Self {
        Self {
            minimum: minimum.max(0.),
            height: height.max(0.),
            gap: gap.max(0.),
            bounds: Rect::default(),
            cells: Vec::new(),
            weights: Vec::new(),
        }
    }

    pub fn push(&mut self, cell: Box<dyn Widget>, weight: f64) {
        self.cells.push(cell);
        self.weights.push(if weight.is_finite() && weight > 0. {
            weight
        } else {
            1.
        });
    }
}

impl Widget for WeightedWrapRow {
    fn type_name(&self) -> &'static str {
        "WeightedWrapRow"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.cells
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.cells
    }
    fn h_anchor(&self) -> HAnchor {
        HAnchor::STRETCH
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }

    fn layout(&mut self, size: Size) -> Size {
        let gap = self.gap;
        let pitch = self.height + gap;
        let width = size.width.max(0.);
        // Keep complete rows together where possible. Balance a split
        // (two pairs instead of three plus a lone card) without using
        // live text widths, so a changing measurement cannot move a row.
        let n = self.cells.len();
        self.weights.resize(n, 1.);
        let per_line = (1..=n)
            .map(|lines| n.div_ceil(lines))
            .find(|&count| {
                self.weights.chunks(count).all(|line| {
                    line.len() == 1
                        || line.iter().sum::<f64>() * self.minimum + gap * (line.len() - 1) as f64
                            <= width
                })
            })
            .unwrap_or(1);
        let lines = n.div_ceil(per_line);
        let height = (lines as f64 * pitch - gap).max(0.);
        for (i, (cells, weights)) in self
            .cells
            .chunks_mut(per_line)
            .zip(self.weights.chunks(per_line))
            .enumerate()
        {
            let unit = (width - gap * (cells.len() - 1) as f64) / weights.iter().sum::<f64>();
            let y = height - self.height - i as f64 * pitch;
            let mut x: f64 = 0.;
            for (cell, weight) in cells.iter_mut().zip(weights) {
                let right = x + unit * weight;
                let w = right.round() - x.round();
                cell.layout(Size::new(w, self.height));
                cell.set_bounds(Rect::new(x.round(), y, w, self.height));
                x = right + gap;
            }
        }
        self.bounds = Rect::new(0., 0., width, height);
        Size::new(width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_balances_lines_then_restores_proportions() {
        let mut row = WeightedWrapRow::new(100., 40., 6.);
        assert_eq!(row.layout(Size::new(350., 500.)).height, 0.);
        for weight in [1., 1., 1., 2.] {
            row.push(Box::new(crate::SizedBox::new()), weight);
        }
        assert_eq!(row.layout(Size::new(350., 500.)).height, 86.);
        assert_eq!(row.children()[1].bounds(), Rect::new(178., 46., 172., 40.));
        assert_eq!(row.children()[2].bounds(), Rect::new(0., 0., 115., 40.));
        assert_eq!(row.layout(Size::new(80., 500.)).height, 178.);
        assert_eq!(row.children()[3].bounds(), Rect::new(0., 0., 80., 40.));
        assert_eq!(row.layout(Size::new(518., 500.)).height, 40.);
        assert_eq!(row.children()[3].bounds(), Rect::new(318., 0., 200., 40.));
    }
}
