//! Camera navigation shared by mesh previews and editing viewports.
//! Editors can host the cube on their own camera, add buttons to the ring,
//! and override a drag for selection or a tool without forking the widget.

pub use agg_gui::widgets::tumble_cube::{TumbleCubeCamera, TumbleCubeStyle, TUMBLE_CUBE_SIZE};
use agg_gui::{Point, Size};

mod cube;
mod preview;
pub mod ring;
pub use cube::{tumble_cube, OrbitCube};
pub use preview::{Navigation, NavigationDisplay};

/// Which view mode is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NavigationMode {
    /// Turn the camera with a left drag.
    Rotate,
    /// Zoom the camera with a left drag.
    Scale,
    /// Pan the camera with a left drag.
    Translate,
    /// Select and drag parts with the left button (the mode a view starts in).
    #[default]
    PartSelect,
}

impl NavigationMode {
    /// Every mode, in the HUD's order: part select, rotate, pan, zoom.
    pub const ALL: [NavigationMode; 4] = [
        NavigationMode::PartSelect,
        NavigationMode::Rotate,
        NavigationMode::Translate,
        NavigationMode::Scale,
    ];

    /// The mode's name in the inspector and tests.
    pub fn name(self) -> &'static str {
        match self {
            NavigationMode::Rotate => "Rotate",
            NavigationMode::Scale => "Scale",
            NavigationMode::Translate => "Translate",
            NavigationMode::PartSelect => "PartSelect",
        }
    }
}

/// The buttons and keys of a press, as `View3DWidget.OnMouseDown` reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PressKeys {
    pub right_button: bool,
    pub middle_button: bool,
    /// Control held; on a Mac, Command (agg reports both as Control).
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
}

impl PressKeys {
    pub fn new(button: agg_gui::MouseButton, modifiers: agg_gui::Modifiers) -> Self {
        Self {
            right_button: button == agg_gui::MouseButton::Right,
            middle_button: button == agg_gui::MouseButton::Middle,
            control: modifiers.ctrl || modifiers.meta,
            shift: modifiers.shift,
            alt: modifiers.alt,
        }
    }
}

/// The press's transform override: the mode a press switches the view
/// to for the length of its gesture, or `None` when it keeps the active one. A right press or any
/// press with Control held turns the camera, pans with Shift added, zooms with Alt added; a
/// middle press pans.
pub fn gesture_override(keys: PressKeys) -> Option<NavigationMode> {
    if keys.right_button || keys.control {
        if keys.shift {
            Some(NavigationMode::Translate)
        } else if keys.alt {
            Some(NavigationMode::Scale)
        } else {
            Some(NavigationMode::Rotate)
        }
    } else if keys.middle_button {
        Some(NavigationMode::Translate)
    } else {
        None
    }
}

/// One element of the camera HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudElement {
    TumbleCube,
    Home,
    ZoomToSelection,
    Turntable,
    Projection,
    Mode(NavigationMode),
}

/// Where on the ring (a fraction of a turn counter-clockwise from straight up about the cube)
/// `element` sits in the editor pose.
pub fn ring_turns(element: HudElement) -> f64 {
    match element {
        HudElement::TumbleCube => 0.0,
        HudElement::Home => 0.3,
        HudElement::ZoomToSelection => 0.4,
        HudElement::Turntable => -0.4,
        HudElement::Projection => -0.3,
        HudElement::Mode(NavigationMode::PartSelect) => 0.15,
        HudElement::Mode(NavigationMode::Rotate) => 0.05,
        HudElement::Mode(NavigationMode::Translate) => -0.05,
        HudElement::Mode(NavigationMode::Scale) => -0.15,
    }
}

pub const TUMBLE_CUBE_CONTROL_NAME: &str = "Tumble Cube Control";
pub const TUMBLE_CUBE_MARGIN_RIGHT: f64 = 40.0;
pub const TUMBLE_CUBE_MARGIN_TOP: f64 = 45.0;
pub const HUD_RING_RADIUS: f64 = 70.0;
pub const BUTTON_SIZE: f64 = 32.0;

pub fn cube_center_from_right_top() -> Point {
    Point::new(
        TUMBLE_CUBE_MARGIN_RIGHT + TUMBLE_CUBE_SIZE / 2.,
        TUMBLE_CUBE_MARGIN_TOP + TUMBLE_CUBE_SIZE / 2.,
    )
}

/// Offset from the cube centre in logical pixels, Y up. Hosts can place
/// additional controls at arbitrary angles (radians counterclockwise from up).
pub fn ring_offset(angle: f64) -> Point {
    Point::new(
        -angle.sin() * HUD_RING_RADIUS,
        angle.cos() * HUD_RING_RADIUS,
    )
}

pub fn rotated_margin(size: Size, angle: f64) -> Point {
    let c = cube_center_from_right_top();
    let d = ring_offset(angle);
    Point::new(c.x - size.width / 2. - d.x, c.y - size.height / 2. - d.y)
}

impl HudElement {
    pub fn angle(self) -> f64 {
        ring_turns(self) * std::f64::consts::TAU
    }
}
