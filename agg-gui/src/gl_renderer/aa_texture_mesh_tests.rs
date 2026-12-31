//! Rust-only tests of `aa_texture_mesh.rs`: they evaluate the mesh the way
//! the GPU does (the texcoord `U` interpolated across each triangle, read
//! through the 1024-wide alpha-step texture with LINEAR filtering) and check
//! coverage at chosen points.  The cross-backend goldens in
//! `agg-gui-wgpu/src/golden/golden_2d_primitive_tests.rs` check the same
//! shapes against the software renderer.

use super::aa_texture_mesh::{draw_1_edge_triangle, tessellate_path_aa_texture, AaTexVertex};
use crate::draw_ctx::FillRule;
use agg_rust::path_storage::PathStorage;

fn polygon(points: &[(f64, f64)]) -> PathStorage {
    polygons(&[points])
}

fn polygons(outlines: &[&[(f64, f64)]]) -> PathStorage {
    let mut path = PathStorage::new();
    for points in outlines {
        path.move_to(points[0].0, points[0].1);
        for p in &points[1..] {
            path.line_to(p.0, p.1);
        }
        path.close_polygon(0);
    }
    path
}

/// The alpha-step texture under LINEAR filtering: texel 0 (alpha 0) has its
/// centre at `U = 0.5 / 1024`, texel 1 (opaque) at `1.5 / 1024`.
fn step_alpha(u: f32) -> f32 {
    (u * 1024.0 - 0.5).clamp(0.0, 1.0)
}

/// The alpha the mesh paints at `p`: source-over of every triangle that
/// covers it (one colour, so only the alphas combine).
fn coverage(mesh: &(Vec<AaTexVertex>, Vec<u32>), p: [f32; 2]) -> f32 {
    let (verts, indices) = mesh;
    let mut alpha = 0.0f32;
    for t in indices.chunks_exact(3) {
        let (a, b, c) = (
            verts[t[0] as usize],
            verts[t[1] as usize],
            verts[t[2] as usize],
        );
        let cross = |o: [f32; 2], u: [f32; 2], v: [f32; 2]| {
            (u[0] - o[0]) * (v[1] - o[1]) - (u[1] - o[1]) * (v[0] - o[0])
        };
        let area = cross(a.pos, b.pos, c.pos);
        if area.abs() < 1e-9 {
            continue;
        }
        let wa = cross(b.pos, c.pos, p) / area;
        let wb = cross(c.pos, a.pos, p) / area;
        let wc = cross(a.pos, b.pos, p) / area;
        if wa < 0.0 || wb < 0.0 || wc < 0.0 {
            continue;
        }
        let u = wa * a.uv[0] + wb * b.uv[0] + wc * c.uv[0];
        let s = step_alpha(u);
        alpha = s + alpha * (1.0 - s);
    }
    alpha
}

/// Distance from `p` to the segment `a`–`b`.
fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (qx, qy) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - qx).powi(2) + (p[1] - qy).powi(2)).sqrt()
}

fn inside(p: [f32; 2], poly: &[[f32; 2]]) -> bool {
    let mut odd = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                odd = !odd;
            }
        }
    }
    odd
}

/// Every point inside `points` at least `margin` from its outline is opaque.
fn assert_opaque_inside(points: &[(f64, f64)], margin: f32) {
    let mesh =
        tessellate_path_aa_texture(&mut polygon(points), FillRule::NonZero).expect("tessellates");
    let poly: Vec<[f32; 2]> = points.iter().map(|p| [p.0 as f32, p.1 as f32]).collect();
    let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in &poly {
        for k in 0..2 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let mut y = min[1];
    while y <= max[1] {
        let mut x = min[0];
        while x <= max[0] {
            let p = [x, y];
            let edge = (0..poly.len())
                .map(|i| segment_distance(p, poly[i], poly[(i + 1) % poly.len()]))
                .fold(f32::MAX, f32::min);
            if inside(p, &poly) && edge >= margin {
                let a = coverage(&mesh, p);
                assert!(a > 0.999, "alpha {a} at {p:?}, {edge} inside the outline");
            }
            x += 0.25;
        }
        y += 0.25;
    }
}

/// tess2 fans the star's reflex vertices into triangles whose third vertex
/// lies past the end of their outline edge; the interior beyond that edge's
/// end must stay solid, not ramp by distance to the edge's line.
#[test]
fn rust_only_reflex_vertices_leave_the_interior_solid() {
    let star: Vec<(f64, f64)> = (0..10)
        .map(|point| {
            let angle = point as f64 * std::f64::consts::PI * 2.0 / 10.0;
            let radius = if point % 2 == 0 { 80.0 } else { 32.0 };
            (110.0 + angle.cos() * radius, 270.0 + angle.sin() * radius)
        })
        .collect();
    assert_opaque_inside(&star, 0.6);
}

/// An arrow's barbs are acute corners whose triangles have two outline
/// edges; a point just inside the corner tip is only partly covered, and
/// the interior away from the edges is still solid.
#[test]
fn rust_only_acute_corners_ramp_on_the_inside() {
    let arrow = [
        (0.0, -18.0),
        (70.0, -18.0),
        (70.0, -34.0),
        (104.0, 0.0),
        (70.0, 34.0),
        (70.0, 18.0),
        (0.0, 18.0),
    ];
    let mesh =
        tessellate_path_aa_texture(&mut polygon(&arrow), FillRule::NonZero).expect("tessellates");
    // A tenth of a pixel inside both edges at the barb (70, 34).
    let tip = coverage(&mesh, [70.1, 33.6]);
    assert!(tip < 0.9, "barb tip alpha {tip}");
    assert_opaque_inside(&arrow, 0.6);
}

/// tess2 can emit a sliver whose third vertex sits one f32 step past the end
/// of its outline edge (seen drawing MatterCAD's tab bar).  The obtuse-angle
/// split fans the edge to the sliver's incentre, which rounds to that same
/// third vertex; the split must still happen only once, not recurse on
/// identical arguments until the stack overflows.
#[test]
fn rust_only_a_sliver_past_its_edge_end_splits_once() {
    let mut verts = Vec::new();
    let mut indices = Vec::new();
    draw_1_edge_triangle(
        &mut verts,
        &mut indices,
        [410.5, 694.0],
        [417.5, 679.0],
        [417.500_03, 679.0],
    );
    // One five-vertex fan to the incentre and two opaque fill triangles.
    assert_eq!(verts.len(), 5 + 3 + 3);
    assert_eq!(indices.len(), 9 + 3 + 3);
    assert!(verts
        .iter()
        .all(|v| v.pos.iter().chain(&v.uv).all(|c| c.is_finite())));
}

/// `points` turned by `degrees`, scaled, and moved to where no coordinate is
/// a round number.
fn turned(points: &[(f64, f64)], degrees: f64, scale: f64) -> Vec<(f64, f64)> {
    let (s, c) = degrees.to_radians().sin_cos();
    points
        .iter()
        .map(|&(x, y)| {
            let (x, y) = (x * scale, y * scale);
            (240.3 + c * x - s * y, 240.7 + s * x + c * y)
        })
        .collect()
}

/// Every edge of the polygon `points` fades as [`assert_edges_fade`] has it,
/// and its inside is opaque.
fn assert_every_edge_fades(points: &[(f64, f64)], what: &str) {
    let mesh =
        tessellate_path_aa_texture(&mut polygon(points), FillRule::NonZero).expect("tessellates");
    assert_edges_fade(&mesh, points, what);
    assert_opaque_inside(points, 0.6);
}

/// Every outline edge of `points` (counter-clockwise) fades from a tenth of a
/// pixel inside to a tenth outside, all along it but for the corners, where
/// two fades meet.
fn assert_edges_fade(mesh: &(Vec<AaTexVertex>, Vec<u32>), points: &[(f64, f64)], what: &str) {
    let mut sampled = 0;
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let (dx, dy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let mut along = 1.51;
        while along < len - 1.5 {
            // Outside is to the right of a counter-clockwise outline.
            for (out, expected) in [(-0.1, 0.6), (0.1, 0.4), (0.7, 0.0)] {
                let p = [
                    (a.0 + dx * along + dy * out) as f32,
                    (a.1 + dy * along - dx * out) as f32,
                ];
                let alpha = coverage(mesh, p);
                assert!(
                    (alpha - expected).abs() < 0.02,
                    "{what}: alpha {alpha}, not {expected}, {out} outside edge {a:?} to {b:?}, \
                     {along} along it"
                );
                sampled += 1;
            }
            along += 0.37;
        }
    }
    assert!(sampled > 0, "{what}: no edge is long enough to look at");
}

const TURNS: [f64; 4] = [0.0, 90.0, 180.0, 270.0];
const SCALES: [f64; 4] = [1.0, 1.37, 2.0, 5.3];

/// An 'H' lying as the letter does before it is turned.
const H: [(f64, f64); 12] = [
    (0.0, 0.0),
    (4.0, 0.0),
    (4.0, 8.0),
    (12.0, 8.0),
    (12.0, 0.0),
    (16.0, 0.0),
    (16.0, 20.0),
    (12.0, 20.0),
    (12.0, 12.0),
    (4.0, 12.0),
    (4.0, 20.0),
    (0.0, 20.0),
];

/// The ends of an 'H's bar are in line with its stems' corners, so tess2 puts
/// a stem's side on triangles without width, which have no room for a fade.
#[test]
fn rust_only_an_h_has_soft_edges_at_every_quarter_turn() {
    for degrees in TURNS {
        for scale in SCALES {
            let points = turned(&H, degrees, scale);
            assert_every_edge_fades(&points, &format!("H at {degrees} degrees, {scale}x"));
        }
    }
}

/// Many teeth on one line give tess2 a run of triangles without width that
/// lie on each other.
#[test]
fn rust_only_a_comb_has_soft_edges_at_every_quarter_turn() {
    let mut comb = vec![(0.0, 0.0), (16.0, 0.0)];
    for tooth in 0..4 {
        let y = 5.0 + 10.0 * f64::from(tooth);
        comb.extend([(16.0, y), (24.0, y), (24.0, y + 5.0), (16.0, y + 5.0)]);
    }
    comb.extend([(16.0, 45.0), (0.0, 45.0)]);
    for degrees in TURNS {
        for scale in SCALES {
            let points = turned(&comb, degrees, scale);
            assert_every_edge_fades(&points, &format!("comb at {degrees} degrees, {scale}x"));
        }
    }
}

/// A side divided into points closer together than a sliver is high gives long
/// triangles between them that are all slivers.  Taking one away for the
/// outline must not make the next one the outline in its turn, until the whole
/// inside is gone.
#[test]
fn rust_only_a_finely_divided_side_leaves_the_inside_whole() {
    for (width, height, points) in [
        (100.0, 20.0, 25_000),
        (100.0, 3.0, 3_100),
        (300.0, 1.0, 1_100),
    ] {
        let mut outline = vec![
            (10.0, 10.0),
            (10.0 + width, 10.0),
            (10.0 + width, 10.0 + height),
        ];
        outline.extend((0..points).map(|i| {
            let down = f64::from(i) / f64::from(points);
            (10.0, 10.0 + height * (1.0 - down))
        }));
        let mesh = tessellate_path_aa_texture(&mut polygon(&outline), FillRule::NonZero)
            .expect("tessellates");
        for across in [0.02, 0.2, 0.5, 0.8, 0.98] {
            for up in [0.4, 0.5, 0.6] {
                // Nearer to the outline than half a pixel is no inside.
                if height * (0.5 - (up - 0.5_f64).abs()) < 0.5 {
                    continue;
                }
                let p = [(10.0 + across * width) as f32, (10.0 + up * height) as f32];
                let alpha = coverage(&mesh, p);
                assert!(
                    alpha > 0.99,
                    "{width} x {height}, side in {points}: alpha {alpha} at {p:?}"
                );
            }
        }
    }
}

/// A shape whose slivers nothing can be done about, here a half disc with a
/// finely divided arc, does not keep another in the same path from being
/// mended, whichever comes first.
#[test]
fn rust_only_a_half_disc_leaves_an_h_beside_it_soft() {
    let h = turned(&H, 0.0, 1.37);
    for (radius, segments) in [(5.0, 200), (10.0, 300), (40.0, 500)] {
        let half_disc: Vec<(f64, f64)> = (0..=segments)
            .map(|i| {
                let (s, c) = (f64::from(i) / f64::from(segments) * std::f64::consts::PI).sin_cos();
                (60.3 + radius * c, 150.7 + radius * s)
            })
            .collect();
        for outlines in [[&half_disc[..], &h[..]], [&h[..], &half_disc[..]]] {
            let mesh = tessellate_path_aa_texture(&mut polygons(&outlines), FillRule::NonZero)
                .expect("tessellates");
            let first = if outlines[0].len() == h.len() {
                "H"
            } else {
                "half disc"
            };
            let what = format!("H with a half disc of radius {radius}, {first} first");
            assert_edges_fade(&mesh, &h, &what);
        }
    }
}

/// Two boxes side by side whose tops differ by less than a fade is wide.  The
/// long top edge has room for its fade, and must not lose it to make some for
/// the step beside it.
#[test]
fn rust_only_a_small_step_leaves_the_long_edge_beside_it_soft() {
    for step in [0.0012, 0.002, 0.05, 0.2, 0.4] {
        for (dx, dy) in [(0.0, 0.0), (60.3, 0.7)] {
            for near in [200.0, 149.0] {
                let boxes = [
                    (140.0, 100.0),
                    (140.0, 88.0),
                    (near, 88.0),
                    (near + 8.0, 88.0),
                    (near + 8.0, 100.0 - step),
                    (near, 100.0 - step),
                    (near, 100.0),
                ]
                .map(|(x, y)| (x + dx, y + dy));
                let mesh = tessellate_path_aa_texture(&mut polygon(&boxes), FillRule::NonZero)
                    .expect("tessellates");
                let (left, right) = (boxes[0], boxes[6]);
                let mut x = left.0 + 1.51;
                while x < right.0 - 1.5 {
                    let alpha = coverage(&mesh, [x as f32, (left.1 - 0.1) as f32]);
                    assert!(
                        (alpha - 0.6).abs() < 0.02,
                        "step {step} at {right:?}: alpha {alpha} a tenth inside at x {x}"
                    );
                    x += 0.37;
                }
            }
        }
    }
}
