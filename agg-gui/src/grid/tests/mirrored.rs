//! Tests of a view whose columns run from right to left (`GridView::mirrored`).

use crate::geometry::Point;
use crate::grid::{Area, CellPos, CellRange, GridHit, GridView, UniformLines};

/// The same view both ways: 26 columns of 50 with a header of 40, the first
/// frozen, scrolled 75.
fn both(
    width: f64,
    zoom: f64,
    scale: f64,
    check: impl Fn(&GridView<'_, UniformLines, UniformLines>, &GridView<'_, UniformLines, UniformLines>),
) {
    let rows = UniformLines {
        count: 100,
        size: 20.0,
    };
    let cols = UniformLines {
        count: 26,
        size: 50.0,
    };
    let view = |mirrored| {
        let mut view = GridView::new(&rows, &cols, width, 300.0);
        (view.header_w, view.header_h) = (40.0, 20.0);
        (view.frozen_rows, view.frozen_cols) = (2, 1);
        // On a whole device pixel, as it has to be.
        view.scroll = (if scale == 1.0 { 75.0 } else { 80.0 }, 30.0);
        (view.zoom, view.scale) = (zoom, scale);
        view.mirrored = mirrored;
        view
    };
    check(&view(false), &view(true));
}

#[test]
fn the_first_column_is_at_the_right() {
    both(400.0, 1.0, 1.0, |_, v| {
        assert_eq!(v.cells(), Area::new(0.0, 20.0, 360.0, 300.0));
        assert_eq!(v.scrolled(), Area::new(0.0, 60.0, 310.0, 300.0));
        assert_eq!(v.col_span(0), (310.0, 360.0));
        assert_eq!(v.col_span(2), (285.0, 335.0));
        assert_eq!(
            v.cell(CellPos::new(0, 0)),
            Area::new(310.0, 20.0, 360.0, 40.0)
        );
        let block = CellRange::new(CellPos::new(5, 3), CellPos::new(5, 4));
        assert_eq!(v.range(block), Area::new(185.0, 90.0, 285.0, 110.0));
        let hit = |x| v.hit(Point::new(x, 5.0));
        assert_eq!(hit(399.0), Some(GridHit::Corner));
        assert_eq!(hit(360.0), Some(GridHit::Corner));
        assert_eq!(hit(359.0), Some(GridHit::ColHeader(0)));
        assert_eq!(hit(310.0), Some(GridHit::ColHeader(0)));
        assert_eq!(hit(309.0), Some(GridHit::ColHeader(2)));
        assert_eq!(hit(400.0), None);
        assert_eq!(v.nearest_col(500.0), Some(0));
        assert_eq!(v.nearest_col(-10.0), v.nearest_col(0.0));
    });
}

#[test]
fn every_pixel_is_the_plain_one_turned_over() {
    for width in [400.0, 400.4, 401.0] {
        for (zoom, scale) in [(1.0, 1.0), (0.87, 1.5), (1.33, 2.0), (1.1, 1.25)] {
            both(width, zoom, scale, |plain, turned| {
                let pixels = (width * scale).round() as usize;
                for i in 1..pixels - 1 {
                    let x = i as f64 / scale;
                    let there = Point::new(x, 100.0);
                    // The same pixel counted from the other side.
                    let back = Point::new((pixels - 1 - i) as f64 / scale, 100.0);
                    assert_eq!(
                        turned.hit(there),
                        plain.hit(back),
                        "{x} {width} {zoom} {scale}"
                    );
                    assert_eq!(turned.nearest_col(x), plain.nearest_col(back.x), "{x}");
                }
            });
        }
    }
}

#[test]
fn what_is_painted_is_what_is_hit() {
    both(400.4, 1.1, 1.25, |plain, turned| {
        let panes = turned.panes();
        assert_eq!(panes.len(), plain.panes().len());
        for (pane, other) in panes.iter().zip(plain.panes()) {
            assert_eq!((&pane.rows, &pane.cols), (&other.rows, &other.cols));
            assert!((pane.clip.width() - other.clip.width()).abs() < 1e-9);
            for (col, left, right) in turned.col_spans(pane.cols.clone()) {
                assert_eq!((left, right), turned.col_span(col));
                let pixel = left * 1.25;
                assert!((pixel - pixel.round()).abs() < 1e-6, "a whole device pixel");
                for x in [left, right - 0.8] {
                    let p = Point::new(x, pane.clip.top + 1.0);
                    if pane.clip.contains(p) {
                        let hit = turned.hit(p);
                        assert!(
                            matches!(hit, Some(GridHit::Cell(c)) if c.col == col),
                            "{hit:?}"
                        );
                    }
                }
            }
        }
        let clips: Vec<_> = turned.col_bands().map(|(_, l, r)| (l, r)).collect();
        assert_eq!(
            clips[0].1, clips[1].0,
            "the frozen one is right of the other"
        );
        // Scrolling is counted along the columns.
        let far = CellRange::from(CellPos::new(50, 20));
        assert_eq!(turned.scroll_to(far), plain.scroll_to(far));
        assert_eq!(turned.max_scroll(), plain.max_scroll());
    });
}
