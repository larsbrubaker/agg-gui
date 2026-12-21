//! Offset viewport, capture and camera tests for both preview apps.
use super::*;
use agg_gui::{clock, Modifiers};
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
