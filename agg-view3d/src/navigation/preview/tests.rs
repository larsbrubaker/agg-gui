//! Offset viewport, capture and camera tests for both preview apps.
use super::*;
use agg_gui::{clock, Color, Framebuffer, GfxCtx, Modifiers};
use glam::{Quat, Vec3};
use std::time::Duration;

const RECT: Rect = Rect::new(120., 80., 600., 400.);
const CENTER: Point = Point::new(630., 385.);

fn press(pos: Point) -> Event {
    Event::MouseDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn release(pos: Point) -> Event {
    Event::MouseUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn click(view: &mut MeshViewer, pos: Point) {
    assert!(view.on_navigation_event(RECT, &press(pos)).is_consumed());
    assert!(view.on_navigation_event(RECT, &release(pos)).is_consumed());
}

#[test]
fn ring_commands_and_drag_modes_share_the_viewer_camera() {
    let mut v = MeshViewer::default();
    let l = Layout::new(RECT, v.navigation.display).unwrap();
    for item in BUTTONS {
        assert_eq!(l.hit(l.center(item)), Some(item));
    }
    let drag = |v: &mut MeshViewer, mode| {
        click(v, l.center(Element::Mode(mode)));
        let end = Point::new(490., 320.);
        v.on_navigation_event(RECT, &press(Point::new(420., 280.)));
        v.on_navigation_event(RECT, &Event::MouseMove { pos: end });
        v.on_navigation_event(RECT, &release(end));
    };
    let before = v.camera.clone();
    drag(&mut v, Mode::Translate);
    assert_ne!(v.camera.center, before.center);
    assert_eq!(v.camera.orientation, before.orientation);
    drag(&mut v, Mode::Scale);
    assert!(v.camera.radius < before.radius);
    click(&mut v, l.center(Element::Home));
    assert_eq!(v.camera.center, before.center);
    click(&mut v, l.center(Element::Projection));
    click(&mut v, l.center(Element::Turntable));
    assert_ne!(v.camera.projection, before.projection);
    assert_ne!(v.camera.orbit_mode, before.orbit_mode);
}

#[test]
fn cube_matches_the_camera_and_snaps_to_the_visible_face() {
    let _clock = clock::scoped_virtual(None);
    let mut v = MeshViewer::default();
    v.camera.orientation = Quat::from_rotation_x(1.49);
    let start = v.camera.orientation;
    click(&mut v, CENTER);
    clock::advance(Duration::from_millis(125));
    assert!(v.navigation.advance(&mut v.camera));
    assert_ne!(start, v.camera.orientation);
    clock::advance(Duration::from_millis(125));
    assert!(v.navigation.advance(&mut v.camera));
    assert!((v.camera.orientation * Vec3::Z - Vec3::NEG_Y).length() < 1e-5);
    assert!((v.camera.orientation * Vec3::Y - Vec3::Z).length() < 1e-5);
    assert!(!v.navigation.advance(&mut v.camera));
}

#[test]
fn captured_cube_drag_survives_leave_but_ends_on_capture_loss() {
    let mut v = MeshViewer::default();
    let start = v.camera.orientation;
    v.on_navigation_event(RECT, &press(CENTER));
    v.on_navigation_event(RECT, &Event::MouseLeave);
    v.on_navigation_event(
        RECT,
        &Event::MouseMove {
            pos: Point::new(745., 385.),
        },
    );
    let rotated = v.camera.orientation;
    assert_ne!(start, rotated);
    v.on_navigation_event(RECT, &Event::MouseCaptureLost);
    v.on_navigation_event(RECT, &Event::MouseMove { pos: CENTER });
    assert_eq!(rotated, v.camera.orientation);
    assert!(!v.on_navigation_event(RECT, &release(CENTER)).is_consumed());
}

#[test]
fn hidden_controls_pass_through_and_editor_selection_can_own_left_press() {
    let mut v = MeshViewer::default();
    ViewAction::Navigation.apply(&mut v);
    assert!(!ViewAction::Navigation.active(&v));
    v.navigation.mode = Mode::PartSelect;
    assert!(!v.on_navigation_event(RECT, &press(CENTER)).is_consumed());
    let mut ctrl = press(CENTER);
    if let Event::MouseDown { modifiers, .. } = &mut ctrl {
        modifiers.ctrl = true;
    }
    assert!(v.on_navigation_event(RECT, &ctrl).is_consumed());
    v.on_navigation_event(RECT, &release(CENTER));
    assert_eq!(v.navigation.mode, Mode::PartSelect);
    ViewAction::Navigation.apply(&mut v);
    assert!(v.on_navigation_event(RECT, &press(CENTER)).is_consumed());
    assert!(
        !Layout::new(Rect::new(0., 0., 200., 170.), v.navigation.display)
            .unwrap()
            .ring
    );
}

#[test]
fn mattercad_ring_has_four_modes_and_two_pairs() {
    let layout = Layout::new(RECT, NavigationDisplay::Ring).unwrap();
    for item in [Element::Mode(Mode::PartSelect), Element::ZoomToSelection] {
        assert_eq!(layout.hit(layout.center(item)), Some(item));
    }
    let mut v = MeshViewer::default();
    click(&mut v, layout.center(Element::Mode(Mode::PartSelect)));
    assert_eq!(v.navigation.mode, Mode::PartSelect);
    let q = Quat::from_rotation_z(0.65);
    v.camera.orientation = q;
    v.camera.center = Vec3::X.to_array();
    click(&mut v, layout.center(Element::ZoomToSelection));
    assert_eq!(v.camera.orientation, q);
    assert_eq!(v.camera.center, [0.; 3]);
}

#[test]
fn mattercad_press_overrides_last_for_one_scene_drag() {
    use Mode::{PartSelect, Rotate, Scale, Translate};
    use MouseButton::{Left, Middle, Right};
    for (button, ctrl, meta, shift, alt, expected) in [
        (Right, false, false, false, false, Rotate),
        (Right, false, false, true, false, Translate),
        (Right, false, false, false, true, Scale),
        (Middle, false, false, false, false, Translate),
        (Left, false, true, false, false, Rotate),
        (Left, false, true, true, false, Translate),
        (Left, false, true, false, true, Scale),
        (Left, true, false, false, false, Rotate),
        (Left, true, false, true, true, Translate),
        (Left, true, false, false, true, Scale),
        (Left, false, false, true, false, PartSelect),
    ] {
        let mut view = MeshViewer::default();
        view.navigation.mode = PartSelect;
        let pos = Point::new(240., 180.);
        let event = Event::MouseDown {
            pos,
            button,
            modifiers: Modifiers {
                ctrl,
                meta,
                shift,
                alt,
            },
        };
        let consumed = view.on_navigation_event(RECT, &event).is_consumed();
        assert_eq!(consumed, expected != PartSelect);
        if !consumed {
            continue;
        }
        let Some(Capture::Scene(_, mode)) = view.navigation.capture else {
            panic!("scene capture missing")
        };
        assert_eq!(mode, expected, "{event:?}");
        assert_eq!(view.navigation.active_mode(), expected);
        assert_eq!(view.navigation.mode, PartSelect);
        let initial = view.camera.clone();
        view.on_navigation_event(
            RECT,
            &Event::MouseMove {
                pos: Point::new(270., 210.),
            },
        );
        assert_eq!(
            view.camera.orientation != initial.orientation,
            expected == Rotate
        );
        assert_eq!(view.camera.center != initial.center, expected == Translate);
        assert_eq!(view.camera.radius < initial.radius, expected == Scale);
        view.on_navigation_event(
            RECT,
            &Event::MouseUp {
                pos,
                button,
                modifiers: Modifiers::default(),
            },
        );
        assert!(view.navigation.capture.is_none());
        assert_eq!(view.navigation.active_mode(), PartSelect);
        assert_eq!(view.navigation.mode, PartSelect);
    }
}

/// Moving the ring by whole pixels moves its picture and changes nothing in
/// it. An arc and its round cap meet in points the last bit of a cosine can
/// set apart; stroked as they are, some places get a dark nick at the joint
/// and others none.
#[test]
fn the_ring_bands_look_the_same_wherever_the_viewport_puts_them() {
    const SIDE: usize = 200;
    let bands_at = |dx: usize, dy: usize| {
        let mut fb = Framebuffer::new(SIDE as u32 + 60, SIDE as u32 + 60);
        let mut ctx = GfxCtx::new(&mut fb);
        ctx.clear(Color::white());
        icons::bands(&mut ctx, Point::new(100. + dx as f64, 100. + dy as f64));
        let row = fb.width() as usize * 4;
        (dy..dy + SIDE)
            .flat_map(|y| fb.pixels()[y * row + dx * 4..][..SIDE * 4].to_vec())
            .collect::<Vec<u8>>()
    };
    let here = bands_at(0, 0);
    assert!(here.iter().any(|&v| v < 200), "the bands are drawn");
    for (dx, dy) in [(1, 0), (0, 1), (7, 3), (13, 20), (31, 11), (60, 60)] {
        let there = bands_at(dx, dy);
        let apart = here.iter().zip(&there).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(apart <= Some(2), "moved by ({dx},{dy}): {apart:?}");
    }
}
