use agg_path_edit::{pairs, symmetrize, Anchor, Contour, Point};

fn walk(points: &[(f64, f64)], closed: bool) -> Contour {
    Contour {
        is_closed: closed,
        anchors: points
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| Anchor::new(Point::new(x, y), i as i64))
            .collect(),
    }
}
fn stable(mut path: Vec<Contour>) {
    let before = path.clone();
    for _ in 0..4 {
        assert!(!symmetrize(&mut path, 1., 0.001));
        assert_eq!(path, before);
        let map = pairs(&path, 0.001);
        for (c, row) in map.iter().enumerate() {
            assert_eq!(row.len(), path[c].anchors.len());
            for (i, p) in row.iter().enumerate() {
                let q = map[p.contour][p.index];
                assert_eq!((q.contour, q.index), (c, i));
            }
        }
    }
}
#[test]
fn coincident_points_pair_by_walk_even_with_different_start_and_winding() {
    let a = walk(&[(1., 0.), (3., 4.), (2., 1.)], true);
    let b = walk(&[(1., 0.), (7., 3.), (9., 2.)], true);
    let c = walk(&[(-7., 3.), (-9., 2.), (-1., 0.)], true);
    let d = walk(&[(-1., 0.), (-2., 1.), (-3., 4.)], true);
    let mut path = vec![a, b, c, d];
    assert_eq!(pairs(&path, 0.001)[0][0].contour, 3);
    stable(path.clone());
    path.push(walk(&[(4., 9.), (7., 10.)], false));
    assert!(symmetrize(&mut path, 1., 0.001));
    assert_eq!(path.len(), 6);
    stable(path);
}
#[test]
fn seam_is_single_and_neighbours_split_then_merge() {
    let mut path = vec![walk(&[(0., 0.), (6., 5.), (0., 10.)], false)];
    symmetrize(&mut path, 1., 0.001);
    assert_eq!(path[0].anchors.len(), 4);
    assert!(!path[0].merge(1, 3, 5.));
    assert!(path[0].split(0, Point::new(-2., 0.), 0.001));
    assert_eq!(path[0].anchors.len(), 5);
    stable(path.clone());
    assert!(path[0].merge(0, 1, 0.));
    assert_eq!(path[0].anchors.len(), 4);
    stable(path);
}
#[test]
fn repeated_positions_in_a_walk_do_not_share_a_partner() {
    let a = walk(
        &[
            (1., 0.),
            (3., 4.),
            (1., 0.),
            (-1., 0.),
            (-3., 4.),
            (-1., 0.),
        ],
        true,
    );
    stable(vec![a]);
}
#[test]
fn near_mirror_snaps_without_adding_points() {
    let mut path = vec![walk(&[(-5.0008, 0.), (5., 0.), (5., 9.), (-5., 9.)], true)];
    assert!(!symmetrize(&mut path, 1., 0.001));
    assert_eq!(path[0].anchors[0].position.x, -5.);
    stable(path);
}

#[test]
fn a_subdivided_edge_does_not_produce_overlapping_islands() {
    let mut path = vec![
        walk(&[(1., 0.), (4., 0.), (4., 3.)], true),
        walk(&[(-1., 0.), (-2., 0.), (-4., 0.), (-4., 3.)], true),
    ];
    symmetrize(&mut path, 1., 0.001);
    assert_eq!(path.len(), 2);
    stable(path);
}
