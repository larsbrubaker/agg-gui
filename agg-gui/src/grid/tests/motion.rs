//! Tests of `grid/motion.rs`.

use super::sheet_rows;
use crate::grid::Motion::{
    Down, FirstRow, LastRow, Left, PageDown, PageUp, Right, RowEnd, RowStart, Up,
};
use crate::grid::{move_cell, CellPos, LineSizes, Motion, UniformLines};

const ALL: [Motion; 10] = [
    Up, Down, Left, Right, PageUp, PageDown, RowStart, RowEnd, FirstRow, LastRow,
];

/// Moves over 100 rows of 20 and five columns, 200 a page.
fn moved(row: usize, col: usize, motion: Motion) -> (usize, usize) {
    let rows = UniformLines {
        count: 100,
        size: 20.0,
    };
    let cols = [50.0; 5];
    let to = move_cell(CellPos::new(row, col), motion, &rows, &cols[..], 200.0).unwrap();
    (to.row, to.col)
}

#[test]
fn every_motion_from_the_middle() {
    let to = ALL.map(|motion| moved(50, 2, motion));
    assert_eq!(
        to,
        [
            (49, 2),
            (51, 2),
            (50, 1),
            (50, 3),
            (40, 2),
            (60, 2),
            (50, 0),
            (50, 4),
            (0, 2),
            (99, 2)
        ]
    );
}

#[test]
fn motions_stop_at_the_edges() {
    for motion in [Up, Left, PageUp, RowStart, FirstRow] {
        assert_eq!(moved(0, 0, motion), (0, 0), "{motion:?}");
    }
    for motion in [Down, Right, PageDown, RowEnd, LastRow] {
        assert_eq!(moved(99, 4, motion), (99, 4), "{motion:?}");
    }
    assert_eq!(moved(3, 1, PageUp), (0, 1));
    assert_eq!(moved(95, 1, PageDown), (99, 1));
}

/// Rows can go away under the cursor: it moves from the end.
#[test]
fn a_cursor_past_the_end_comes_back() {
    assert_eq!(moved(500, 9, Up), (99, 4));
    assert_eq!(moved(500, 9, Down), (99, 4));
    assert_eq!(moved(500, 9, Left), (99, 4));
    assert_eq!(moved(500, 9, PageUp), (90, 4));
    for motion in ALL {
        let (row, col) = moved(usize::MAX, usize::MAX, motion);
        assert!(row < 100 && col < 5, "{motion:?}");
    }
}

#[test]
fn hidden_lines_are_passed_over() {
    let rows = [0.0, 20.0, 0.0, 0.0, 20.0, 0.0];
    let cols = [0.0, 30.0, 0.0, 30.0, 0.0];
    let go = |row, col, motion| {
        let to = move_cell(CellPos::new(row, col), motion, &rows[..], &cols[..], 200.0).unwrap();
        (to.row, to.col)
    };
    assert_eq!(go(1, 1, Down), (4, 1));
    assert_eq!(go(4, 1, Up), (1, 1));
    assert_eq!(go(1, 1, Up), (1, 1), "nothing sized above");
    assert_eq!(go(4, 1, Down), (4, 1));
    assert_eq!(go(1, 1, Right), (1, 3));
    assert_eq!(go(1, 3, Right), (1, 3));
    assert_eq!(go(1, 3, Left), (1, 1));
    assert_eq!(go(4, 3, RowStart), (4, 1));
    assert_eq!(go(4, 1, RowEnd), (4, 3));
    assert_eq!(go(4, 1, FirstRow), (1, 1));
    assert_eq!(go(1, 1, LastRow), (4, 1));
    assert_eq!(go(1, 1, PageDown), (4, 1));
    assert_eq!(go(4, 1, PageUp), (1, 1));
    // From a hidden cell, onto a sized one either way.
    assert_eq!(go(2, 2, Down), (4, 3));
    assert_eq!(go(3, 2, Up), (1, 3));
}

/// A page goes by height, and past a row taller than the page all the same.
#[test]
fn pages_go_by_height() {
    let rows = [20.0, 20.0, 500.0, 20.0, 20.0, 20.0];
    let cols = [50.0];
    let page = |row, motion| {
        move_cell(CellPos::new(row, 0), motion, &rows[..], &cols[..], 100.0)
            .unwrap()
            .row
    };
    assert_eq!(page(0, PageDown), 2);
    assert_eq!(page(2, PageDown), 3);
    assert_eq!(page(3, PageDown), 5);
    assert_eq!(page(5, PageUp), 2);
    assert_eq!(page(3, PageUp), 2);
    assert_eq!(page(2, PageUp), 0);
    let none = move_cell(CellPos::new(3, 0), PageDown, &rows[..], &cols[..], 0.0);
    assert_eq!(none, Some(CellPos::new(4, 0)), "a page of no height");
}

#[test]
fn no_cells_is_nowhere_to_go() {
    let some = [20.0, 20.0];
    for none in [&[][..], &[0.0, 0.0][..]] {
        for motion in ALL {
            let from = CellPos::default();
            assert_eq!(move_cell(from, motion, none, &some[..], 100.0), None);
            assert_eq!(move_cell(from, motion, &some[..], none, 100.0), None);
        }
    }
}

#[test]
fn a_sheet_with_a_million_hidden_rows() {
    let rows = sheet_rows();
    let cols = UniformLines {
        count: 16_384,
        size: 64.0,
    };
    let go = |row, motion| {
        move_cell(CellPos::new(row, 16_383), motion, &rows, &cols, 400.0)
            .unwrap()
            .row
    };
    assert_eq!(go(9, Down), 1_000_000);
    assert_eq!(go(1_000_000, Up), 9);
    assert_eq!(go(0, PageDown), 1_000_008);
    assert_eq!(go(1_000_008, PageUp), 0);
    assert_eq!(go(5, LastRow), rows.count() - 1);
}
