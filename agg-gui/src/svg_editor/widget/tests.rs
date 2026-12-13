//! Tests of the self-contained `SvgEditor` driven through its own events: edge and fill drags,
//! double-click splits, Fit curves on sampled outlines (slices of cylinders and rounded cubes)
//! and the grid snap, each checked for one undo step that restores the drawing exactly.
use super::*;
use crate::Modifiers;
fn editor(data: &str) -> SvgEditor {
    let e = SvgEditor::new(Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")).unwrap(),
    ));
    e.load(data).unwrap();
    e.host.state.borrow_mut().zoom = 1.;
    e
}
fn press(e: &mut SvgEditor, p: Point) {
    e.on_event(&Event::MouseDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
}
fn release(e: &mut SvgEditor, p: Point) {
    e.on_event(&Event::MouseUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
}
fn key(e: &mut SvgEditor, key: Key) {
    e.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers {
            ctrl: true,
            ..Default::default()
        },
    });
}
const BOX: &str = "M0 0 L100 0 L100 100 L0 100 Z";
#[test]
fn edge_body_and_close_have_single_step_undo_and_redo() {
    for (x, y, moved) in [
        (50., 0., vec![0, 1]),
        (0., 50., vec![0, 3]),
        (50., 50., vec![0, 1, 2, 3]),
        (0., 0., vec![0]),
    ] {
        let mut e = editor(BOX);
        let before = e.path();
        press(&mut e, Point::new(x, y));
        for i in 1..=10 {
            e.on_event(&Event::MouseMove {
                pos: Point::new(x + i as f64, y + 8.),
            });
        }
        release(&mut e, Point::new(x + 10., y + 8.));
        let after = e.path();
        for i in 0..4 {
            let mut expected = before.contours[0].anchor(i);
            if moved.contains(&i) {
                expected.x += 10.;
                expected.y += 8.;
            }
            assert_eq!(after.contours[0].anchor(i), expected);
        }
        assert_eq!(e.host.state.borrow().undo.len(), 1);
        key(&mut e, Key::Char('z'));
        assert_eq!(e.path(), before);
        key(&mut e, Key::Char('y'));
        assert_eq!(e.path(), after);
    }
}
#[test]
fn escape_rolls_back_and_open_interiors_are_empty() {
    let mut e = editor(BOX);
    let before = e.path();
    press(&mut e, Point::new(50., 50.));
    e.on_event(&Event::MouseMove {
        pos: Point::new(60., 70.),
    });
    key(&mut e, Key::Escape);
    release(&mut e, Point::new(60., 70.));
    assert_eq!(before, e.path());
    assert!(e.host.state.borrow().undo.is_empty());
    let mut open = before;
    open.contours[0].closed = false;
    assert_eq!(hit_shape(&open.contours, Point::new(50., 50.), 5.), None);
}
#[test]
fn double_click_subdivides_without_changing_locus() {
    for data in [
        "M0 0 L100 0",
        "M0 0 Q50 100 100 0",
        "M0 0 C0 100 100 100 100 0",
    ] {
        let mut e = editor(data);
        let before = e.path();
        let c = &before.contours[0];
        let s = c.segments[0];
        let at = s.split(c.start, 0.5).0.end();
        crate::event::begin_press(2, true);
        press(&mut e, at);
        release(&mut e, at);
        crate::event::end_release();
        let after = e.path();
        let parts = &after.contours[0].segments;
        assert_eq!(parts.len(), 2);
        for i in 0..=100 {
            let t = i as f64 / 100.;
            let q = if i <= 50 {
                parts[0].split(c.start, 2. * t)
            } else {
                parts[1].split(at, 2. * t - 1.)
            };
            assert!(distance(q.0.end(), s.split(c.start, t).0.end()) < 1e-8);
        }
        key(&mut e, Key::Char('z'));
        assert_eq!(e.path(), before);
    }
}
#[test]
fn fit_selected_and_all_preserves_corners_and_undo() {
    let mut e = editor(
        "M0 0 L10 7 L20 10 L30 7 L40 0 M60 0 L70 7 L80 10 L90 7 L100 0 M110 0 H150 V40 H110 Z",
    );
    let before = e.path();
    e.host.state.borrow_mut().points = (0..5).map(|i| (0, i)).collect();
    e.host.command(EditorCommand::FitCurves);
    assert!(e.path().contours[0].segments.len() < 4);
    assert_eq!(e.path().contours[1..], before.contours[1..]);
    key(&mut e, Key::Char('z'));
    assert_eq!(e.path(), before);
    e.host.command(EditorCommand::FitCurves);
    assert!(e.path().contours[1].segments.len() < 4);
    assert_eq!(e.path().contours[2], before.contours[2]);
}

#[test]
fn holes_allow_marquee_and_grid_snaps_the_edge_as_a_unit() {
    let mut e = editor("M0 0 H100 V100 H0 Z M25 25 H75 V75 H25 Z");
    assert_eq!(
        hit_shape(&e.path().contours, Point::new(50., 50.), 5.),
        None
    );
    e.set_grid(Some(10.));
    press(&mut e, Point::new(50., 0.));
    e.on_event(&Event::MouseMove {
        pos: Point::new(53., 8.),
    });
    release(&mut e, Point::new(53., 8.));
    assert_eq!(e.path().contours[0].start, Point::new(0., 10.));
    assert_eq!(e.path().contours[0].anchor(1), Point::new(100., 10.));
    assert_eq!(e.path().contours[1].start, Point::new(25., 25.));
}
#[test]
fn a_closed_sampled_ring_keeps_its_seam_and_bends_on_the_return() {
    let mut path = Path::parse("M10 0 L7 7 L0 10 L-7 7 L-10 0 L-7 -7 L0 -10 L7 -7 Z").unwrap();
    assert!(path.fit_curves(&BTreeSet::new(), 0.05));
    let c = &path.contours[0];
    assert!(c.closed && c.welded());
    assert!(c.segments.iter().all(|s| matches!(s, Segment::Cubic(..))));
}

#[test]
fn uneven_three_point_fit_interpolates_the_middle_sample() {
    let mut path = Path::parse("M20 20 L30 27 L40 30").unwrap();
    let c = &path.contours[0];
    let q = c.anchor(1);
    let t = distance(c.start, q) / (distance(c.start, q) + distance(q, c.anchor(2)));
    assert!(path.fit_curves(&BTreeSet::new(), 0.001));
    let c = &path.contours[0];
    assert_eq!(c.segments.len(), 1);
    assert!(distance(c.segments[0].split(c.start, t).0.end(), q) < 1e-9);
}

fn cylinder_slice(clockwise: bool, welded: bool) -> Path {
    let mut samples: Vec<_> = (0..40)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / 40.;
            let rounded = |v: f64| (v * 1000.).round() / 1000.;
            Point::new(
                12. + rounded(10. * angle.cos()),
                -3. + rounded(10. * angle.sin()),
            )
        })
        .collect();
    // The slice crosses a triangle diagonal halfway along one facet.
    let a = samples[39];
    let b = samples[0];
    samples.push(Point::new((a.x + b.x) / 2., (a.y + b.y) / 2.));
    if clockwise {
        samples.reverse();
    }
    let mut c = Contour::new(samples[0]);
    c.closed = true;
    c.segments
        .extend(samples[1..].iter().copied().map(Segment::Line));
    if welded {
        c.segments.push(Segment::Line(c.start));
    }
    Path { contours: vec![c] }
}

#[test]
fn sliced_cylinder_fits_four_smooth_quarters() {
    for clockwise in [false, true] {
        let mut path = cylinder_slice(clockwise, clockwise);
        let mut selection = BTreeSet::new();
        if clockwise {
            selection.extend((0..41).map(|i| (0, i)));
        }
        assert!(path.fit_curves(&selection, 0.05));
        let c = &path.contours[0];
        assert_eq!(c.anchor_count(), 4);
        assert!(c.closed && c.welded());
        for (i, &s) in c.segments.iter().enumerate() {
            let Segment::Cubic(h, _, _) = s else {
                panic!("expected cubic")
            };
            let Segment::Cubic(_, k, _) = c.segments[(i + 3) % 4] else {
                unreachable!()
            };
            let p = c.anchor(i);
            assert!(distance(Point::new((h.x + k.x) / 2., (h.y + k.y) / 2.), p) < 1e-8);
            let cross = (p.x - 12.) * (h.y - p.y) - (p.y + 3.) * (h.x - p.x);
            assert_eq!(cross < 0., clockwise);
            for j in 0..=100 {
                let v = s.split(p, j as f64 / 100.).0.end();
                assert!((distance(v, Point::new(12., -3.)) - 10.).abs() < 0.005);
            }
        }
    }
}

#[test]
fn circle_fit_respects_partial_selection_and_preserves_other_contours() {
    let mut path = cylinder_slice(false, false);
    let mut oval = path.contours[0].map(|p| Point::new(p.x * 1.2, p.y));
    oval.closed = true;
    path.contours.push(oval.clone());
    let before = path.clone();
    let selection = (0..10).map(|i| (0, i)).collect();
    assert!(path.fit_curves(&selection, 0.05));
    assert_eq!(path.contours[1], oval);
    assert!(path.contours[0]
        .segments
        .ends_with(&before.contours[0].segments[9..]));
    let mut all = before;
    assert!(all.fit_curves(&BTreeSet::new(), 0.05));
    assert_eq!(all.contours[0].anchor_count(), 4);
    let c = &all.contours[1];
    assert!((0..c.anchor_count()).any(|i| c.anchor(i).x > 26.));
}

#[test]
fn fitting_a_sliced_cylinder_is_one_reversible_edit() {
    let mut e = editor(&cylinder_slice(false, false).data());
    let before = e.path();
    e.host.command(EditorCommand::FitCurves);
    let fitted = e.path();
    assert_eq!(fitted.contours[0].anchor_count(), 4);
    key(&mut e, Key::Char('z'));
    assert_eq!(e.path(), before);
    key(&mut e, Key::Char('y'));
    assert_eq!(e.path(), fitted);
}

#[test]
fn rounded_cube_slice_keeps_four_straight_sides_and_four_rounds() {
    // 20 mm cube, 3 mm fillets, thirteen facets per quarter.
    let mut points = Vec::new();
    for (corner, (x, y)) in [(7., 7.), (-7., 7.), (-7., -7.), (7., -7.)]
        .into_iter()
        .enumerate()
    {
        for i in 0..=13 {
            let t = std::f64::consts::FRAC_PI_2 * (corner as f64 + i as f64 / 13.);
            let round = |v: f64| (v * 1000.).round() / 1000.;
            points.push(Point::new(round(x + 3. * t.cos()), round(y + 3. * t.sin())));
        }
    }
    for seam in [0, 5, 13] {
        for reverse in [false, true] {
            let mut ring = points.clone();
            ring.rotate_left(seam);
            if reverse {
                ring.reverse();
            }
            let mut c = Contour::new(ring[0]);
            c.closed = true;
            c.segments
                .extend(ring[1..].iter().copied().map(Segment::Line));
            if reverse {
                c.segments.push(Segment::Line(c.start));
            }
            let mut path = Path { contours: vec![c] };
            assert!(path.fit_curves(&BTreeSet::new(), 0.05));
            let c = &path.contours[0];
            let mut sides = 0;
            for i in 0..c.anchor_count() {
                let a = c.anchor(i);
                let s = c.segments.get(i).copied().unwrap_or(Segment::Line(c.start));
                if let Segment::Line(b) = s {
                    assert!((distance(a, b) - 14.).abs() < 1e-8);
                    sides += 1;
                } else if let Segment::Cubic(h, k, b) = s {
                    // A round must meet both axis-aligned sides tangentially.
                    for (end, handle) in [(a, h), (b, k)] {
                        if end.x.abs() == 10. {
                            assert_eq!(end.x, handle.x);
                        } else {
                            assert_eq!(end.y.abs(), 10.);
                            assert_eq!(end.y, handle.y);
                        }
                    }
                } else {
                    panic!("expected a straight side or cubic fillet");
                }
                for j in 0..=100 {
                    let p = s.split(a, j as f64 / 100.).0.end();
                    let r = (p.x.abs() - 7.).max(0.).hypot((p.y.abs() - 7.).max(0.));
                    assert!((r - 3.).abs() < 0.05, "off outline at {p:?}, seam {seam}");
                }
            }
            assert_eq!(sides, 4);
            assert_eq!(c.anchor_count(), 8);
            assert!(c.closed);
        }
    }
}
