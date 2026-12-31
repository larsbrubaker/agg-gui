//! Tests of `sliver_triangles.rs` on meshes made by hand: each arrangement of
//! slivers it has to take apart, and those it leaves alone.  What the result
//! looks like is tested in `aa_texture_mesh_tests.rs`.

use super::sliver_triangles::absorb_slivers;
use super::tess2_bridge::tessellate_interior;
use agg_rust::path_storage::PathStorage;
use std::collections::HashSet;
use std::f64::consts::PI;

type Mesh = (Vec<f32>, Vec<u32>, Vec<u8>);

fn mesh(points: &[[f32; 2]], triangles: &[[u32; 3]]) -> Mesh {
    let indices: Vec<u32> = triangles.concat();
    (points.concat(), indices.clone(), outline_flags(&indices))
}

/// 1 for each side that no other triangle has the other way round, as tess2
/// flags them.
fn outline_flags(indices: &[u32]) -> Vec<u8> {
    let sides: HashSet<(u32, u32)> = (0..indices.len()).map(|i| side(indices, i)).collect();
    (0..indices.len())
        .map(|i| side(indices, i))
        .map(|(a, b)| u8::from(!sides.contains(&(b, a))))
        .collect()
}

fn side(indices: &[u32], corner: usize) -> (u32, u32) {
    let t = corner / 3 * 3;
    (indices[corner], indices[t + (corner + 1) % 3])
}

fn point(verts: &[f32], i: u32) -> [f64; 2] {
    let i = i as usize * 2;
    [f64::from(verts[i]), f64::from(verts[i + 1])]
}

/// Twice the area of a triangle, positive counter-clockwise.
fn doubled_area(verts: &[f32], t: &[u32]) -> f64 {
    let [a, b, c] = [point(verts, t[0]), point(verts, t[1]), point(verts, t[2])];
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn total_area(verts: &[f32], indices: &[u32]) -> f64 {
    indices.chunks(3).map(|t| doubled_area(verts, t)).sum()
}

/// Runs the pass and checks what holds for any mesh: the area is the same,
/// each side is flagged exactly when it is on the outline, and each flagged
/// side has a triangle with some height.
fn absorbed(before: &Mesh) -> (Vec<u32>, Vec<u8>) {
    let (verts, mut indices, mut flags) = before.clone();
    assert!(absorb_slivers(&verts, &mut indices, &mut flags));
    let (was, is) = (total_area(&verts, &before.1), total_area(&verts, &indices));
    assert!((was - is).abs() < 0.01, "area {was} became {is}");
    assert_eq!(flags, outline_flags(&indices), "flags of {indices:?}");
    for corner in (0..indices.len()).filter(|&i| flags[i] == 1) {
        let (a, b) = side(&indices, corner);
        let (p, q) = (point(&verts, a), point(&verts, b));
        let height = doubled_area(&verts, &indices[corner / 3 * 3..][..3])
            / (q[0] - p[0]).hypot(q[1] - p[1]);
        assert!(height > 0.01, "side {a}-{b} has a triangle {height} high");
    }
    (indices, flags)
}

/// Sides on the outline, sorted.
fn outline(indices: &[u32], flags: &[u8]) -> Vec<(u32, u32)> {
    let mut sides: Vec<_> = (0..indices.len())
        .filter(|&i| flags[i] == 1)
        .map(|i| side(indices, i))
        .collect();
    sides.sort_unstable();
    sides
}

/// The outline side is the sliver's long one: it goes, and the triangles on
/// its two short sides are on the outline.
#[test]
fn a_sliver_along_the_outline_hands_its_edge_to_both_neighbours() {
    let before = mesh(
        &[
            [0.0, 0.0],
            [10.0, 0.0],
            [4.0, 0.00001],
            [2.0, 5.0],
            [7.0, 5.0],
        ],
        &[[0, 1, 2], [0, 2, 3], [2, 1, 4]],
    );
    let (indices, flags) = absorbed(&before);
    assert_eq!(indices, [0, 2, 3, 2, 1, 4]);
    assert_eq!(flags, [1, 1, 1, 1, 1, 1]);
}

/// The outline sides are the sliver's short ones: the triangle on its long
/// side is split at the corner between them.
#[test]
fn a_sliver_with_its_long_side_inside_splits_the_triangle_there() {
    let before = mesh(
        &[[0.0, 0.0], [10.0, 0.0], [4.0, -0.00001], [5.0, 5.0]],
        &[[0, 2, 1], [0, 1, 3]],
    );
    let (indices, flags) = absorbed(&before);
    assert_eq!(indices.len(), 6);
    assert_eq!(outline(&indices, &flags), [(0, 2), (1, 3), (2, 1), (3, 0)]);
}

/// The stem of an 'H' as tess2 makes it: two slivers on each other between
/// the stem (long side 0-1) and the bar (its end 2-3).
#[test]
fn a_chain_of_slivers_goes_and_the_bar_stays_joined_to_the_stem() {
    let before = mesh(
        &[
            [0.0, 0.0],
            [18.0, 0.0],
            [8.0, 0.0],
            [10.0, 0.0],
            [9.0, 4.0],
            [9.0, -4.0],
        ],
        &[[0, 5, 1], [0, 1, 3], [0, 3, 2], [2, 3, 4]],
    );
    let (indices, flags) = absorbed(&before);
    assert_eq!(
        outline(&indices, &flags),
        [(0, 5), (1, 3), (2, 0), (3, 4), (4, 2), (5, 1)]
    );
}

/// A sliver whose neighbour is a longer sliver: the longer one goes first.
#[test]
fn a_sliver_on_part_of_a_longer_sliver_goes_after_it() {
    let before = mesh(
        &[[0.0, 0.0], [6.0, 0.0], [3.0, 0.0], [18.0, 0.0], [9.0, -4.0]],
        &[[0, 4, 3], [0, 3, 1], [0, 1, 2]],
    );
    let (indices, flags) = absorbed(&before);
    assert_eq!(
        outline(&indices, &flags),
        [(0, 4), (1, 2), (2, 0), (3, 1), (4, 3)]
    );
}

/// Two corners at one point: whichever of the two equal long sides is on the
/// outline, the triangle on the other one takes it over.
#[test]
fn a_sliver_between_coincident_corners_hands_its_edge_over() {
    let points = [[0.0, 0.0], [10.0, 0.0], [0.0, 0.0], [5.0, 5.0]];
    let (indices, flags) = absorbed(&mesh(&points, &[[0, 2, 1], [0, 1, 3]]));
    assert_eq!(
        (indices.as_slice(), flags.as_slice()),
        (&[0, 1, 3][..], &[1, 1, 1][..])
    );
    let points = [[10.0, 0.0], [0.0, 0.0], [10.0, 0.0], [5.0, 5.0]];
    let (indices, flags) = absorbed(&mesh(&points, &[[1, 2, 0], [1, 0, 3]]));
    assert_eq!(
        (indices.as_slice(), flags.as_slice()),
        (&[1, 0, 3][..], &[1, 1, 1][..])
    );
}

/// Each of these slivers lies on the outline side the one before it leaves, a
/// little farther in.  The distance that counts is to the edge the first one
/// had, so the last, too far from that, stays.
#[test]
fn slivers_are_removed_only_as_far_as_the_first_edge_allows() {
    // Corners 0 and 1 are the ends, 2 to 4 ever farther above the line.
    let (verts, indices, flags) = mesh(
        &[
            [0.0, 0.0],
            [100.0, 0.0],
            [50.0, 0.0008],
            [25.0, 0.0011],
            [12.0, 0.0013],
            [5.0, 20.0],
            [18.0, 20.0],
            [37.0, 20.0],
            [75.0, 20.0],
        ],
        &[
            [0, 1, 2],
            [0, 2, 3],
            [0, 3, 4],
            [0, 4, 5],
            [4, 3, 6],
            [3, 2, 7],
            [2, 1, 8],
        ],
    );
    let (mut i, mut f) = (indices.clone(), flags);
    absorb_slivers(&verts, &mut i, &mut f);
    let farthest = outline(&i, &f)
        .into_iter()
        .filter(|&(a, b)| a < 5 && b < 5)
        .flat_map(|(a, b)| [point(&verts, a)[1], point(&verts, b)[1]])
        .fold(0.0, f64::max);
    assert!(farthest < 0.001_01, "the outline is {farthest} in: {i:?}");
    assert!(i.len() < indices.len(), "nothing was removed");
}

/// A shape that is nothing but slivers is a line someone drew.
#[test]
fn a_hairline_stays_as_it_is() {
    let (verts, indices, flags) = mesh(
        &[[0.0, 0.0], [5000.0, 0.0], [5000.0, 0.0005], [0.0, 0.0005]],
        &[[0, 1, 2], [0, 2, 3]],
    );
    let (mut i, mut f) = (indices.clone(), flags.clone());
    absorb_slivers(&verts, &mut i, &mut f);
    assert_eq!((i, f), (indices, flags));
}

/// A whisker as thin as a hairline on a solid shape stays drawn, as it is
/// where it is alone.
#[test]
fn a_whisker_on_a_solid_shape_stays() {
    let (verts, mut indices, mut flags) = mesh(
        &[
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 5.0],
            [110.0, 5.0],
            [110.0, 5.0005],
            [10.0, 5.0005],
            [10.0, 10.0],
            [0.0, 10.0],
        ],
        &[
            [0, 1, 2],
            [0, 2, 5],
            [0, 5, 7],
            [5, 6, 7],
            [2, 3, 4],
            [2, 4, 5],
        ],
    );
    absorb_slivers(&verts, &mut indices, &mut flags);
    let is_long = |i: usize| {
        let (a, b) = side(&indices, i);
        (point(&verts, a)[0] - point(&verts, b)[0]).abs() > 99.0
    };
    assert!((0..indices.len()).any(|i| flags[i] == 1 && is_long(i)));
}

/// Points closer together on a curve than a sliver is high make slivers whose
/// outline side is their short end.  Its fade has their whole length, so they
/// are not in anyone's way.  The other half of the circle is coarse, so that
/// they are not a hairline.
#[test]
fn a_finely_divided_circle_keeps_its_triangles() {
    let mut points = vec![[0.0, 0.0]];
    for (from, segments) in [(0.0, 10_000), (PI, 10)] {
        points.extend((0..segments).map(|i| {
            let (s, c) = (from + PI * f64::from(i) / f64::from(segments)).sin_cos();
            [(2.0 * c) as f32, (2.0 * s) as f32]
        }));
    }
    let around = points.len() as u32 - 1;
    let triangles: Vec<[u32; 3]> = (0..around)
        .map(|i| [0, i + 1, (i + 1) % around + 1])
        .collect();
    let before = mesh(&points, &triangles);
    assert_eq!(absorbed(&before), (before.1.clone(), before.2.clone()));
}

/// Shallow curves have slivers that no other division helps.  The pass sees
/// that and leaves them, rather than going back and forth until it is stopped.
#[test]
fn shallow_curves_do_not_meet_the_bound() {
    let arc = |x: f64, radius: f64, from: f64, segments: u32| {
        (0..=segments).map(move |i| {
            let (s, c) = (from + PI * f64::from(i) / f64::from(segments)).sin_cos();
            (x + radius * c, 50.7 + radius * s)
        })
    };
    let half_disc = |radius, segments| arc(60.3, radius, 0.0, segments).collect::<Vec<_>>();
    let stadium = |radius| {
        let right = arc(120.3, radius, -PI / 2.0, 200);
        right.chain(arc(20.3, radius, PI / 2.0, 200)).collect()
    };
    for (what, points) in [
        ("half disc of 5", half_disc(5.0, 200)),
        ("half disc of 10", half_disc(10.0, 300)),
        ("half disc of 40", half_disc(40.0, 500)),
        ("stadium of 1", stadium(1.0)),
        ("stadium of 3", stadium(3.0)),
    ] {
        let mut path = PathStorage::new();
        path.move_to(points[0].0, points[0].1);
        for p in &points[1..] {
            path.line_to(p.0, p.1);
        }
        path.close_polygon(0);
        let mut mesh = tessellate_interior(&mut path).expect("tessellates");
        assert!(
            absorb_slivers(&mesh.vertices, &mut mesh.indices, &mut mesh.edge_flags),
            "{what} meets the bound"
        );
    }
}
