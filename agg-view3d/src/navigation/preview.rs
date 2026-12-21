//! Pointer routing and the standard controls for a single-model viewport.
use super::{
    cube_center_from_right_top, gesture_override, ring_offset, HudElement as Element,
    NavigationMode as Mode, OrbitCube, PressKeys, BUTTON_SIZE, TUMBLE_CUBE_SIZE,
};
use crate::{
    camera::{OrbitCamera, OrbitMode, Projection},
    MeshViewer, ViewAction,
};
use agg_gui::{animation::request_draw, DrawCtx, Event, EventResult, MouseButton, Point, Rect};

mod icons;

/// Hide just the overlay or show a cube without the surrounding controls.
/// Pointer navigation remains available with any display setting.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum NavigationDisplay {
    Hidden,
    Cube,
    #[default]
    Ring,
}

const BUTTONS: [Element; 8] = [
    Element::Mode(Mode::PartSelect),
    Element::Mode(Mode::Rotate),
    Element::Mode(Mode::Translate),
    Element::Mode(Mode::Scale),
    Element::Home,
    Element::ZoomToSelection,
    Element::Projection,
    Element::Turntable,
];

#[derive(Clone, Copy)]
enum Capture {
    Cube(Rect),
    Button(Element),
    Scene(Point, Mode),
}

pub struct Navigation {
    pub display: NavigationDisplay,
    /// PartSelect leaves unmodified left presses for host tools.
    pub mode: Mode,
    cube: Option<OrbitCube>,
    capture: Option<Capture>,
    hover: Option<Element>,
}

impl Default for Navigation {
    fn default() -> Self {
        Self {
            display: NavigationDisplay::Ring,
            mode: Mode::Rotate,
            cube: None,
            capture: None,
            hover: None,
        }
    }
}

struct Layout {
    cube: Rect,
    ring: bool,
}

impl Layout {
    fn new(rect: Rect, display: NavigationDisplay) -> Option<Self> {
        let side = TUMBLE_CUBE_SIZE;
        if display == NavigationDisplay::Hidden || rect.width.min(rect.height) < side + 16. {
            return None;
        }
        let ring = display == NavigationDisplay::Ring && rect.width >= 360. && rect.height >= 250.;
        let margin = if ring {
            cube_center_from_right_top()
        } else {
            Point::new(side / 2. + 6., side / 2. + 6.)
        };
        Some(Self {
            cube: Rect::new(
                rect.x + rect.width - margin.x - side / 2.,
                rect.y + rect.height - margin.y - side / 2.,
                side,
                side,
            ),
            ring,
        })
    }

    fn center(&self, item: Element) -> Point {
        let d = ring_offset(item.angle());
        Point::new(
            self.cube.x + self.cube.width / 2. + d.x,
            self.cube.y + self.cube.height / 2. + d.y,
        )
    }

    fn hit(&self, p: Point) -> Option<Element> {
        if self.ring {
            for item in BUTTONS {
                let c = self.center(item);
                if (p.x - c.x).hypot(p.y - c.y) <= BUTTON_SIZE / 2. {
                    return Some(item);
                }
            }
        }
        self.cube.contains(p).then_some(Element::TumbleCube)
    }
}

impl Navigation {
    /// Mode shown by the ring. The user's selection stays in `mode` during a temporary drag.
    pub fn active_mode(&self) -> Mode {
        match self.capture {
            Some(Capture::Scene(_, mode)) => mode,
            _ => self.mode,
        }
    }

    /// Start a scene gesture after HUD hit testing. Hosts that render their own
    /// scene use the returned mode until release, even if modifiers change.
    pub fn begin_scene_drag(&mut self, pos: Point, keys: PressKeys) -> Mode {
        let mode = gesture_override(keys).unwrap_or(self.mode);
        if mode != Mode::PartSelect {
            self.cancel_turn();
            self.capture = Some(Capture::Scene(pos, mode));
        }
        mode
    }

    /// Restore the selected tool after an externally handled drag or capture loss.
    pub fn end_scene_drag(&mut self) {
        if matches!(self.capture, Some(Capture::Scene(..))) {
            self.capture = None;
        }
    }

    /// Status line for the control under the cursor or the current drag mode.
    pub fn hint(&self) -> &'static str {
        match self.hover {
            Some(Element::Mode(Mode::PartSelect)) => "Select with the left button",
            Some(Element::ZoomToSelection) => "Fit the model without rotating",
            Some(Element::Home) => "Reset the view and fit the model (F)",
            Some(Element::Projection) => {
                "Switch between perspective and orthographic projection (O)"
            }
            Some(Element::Turntable) => "Switch between turntable and free rotation (T)",
            Some(Element::TumbleCube) => {
                "Click a face, edge or corner to align the view   Drag to rotate"
            }
            Some(Element::Mode(Mode::Rotate)) => "Rotate the view with a left drag",
            Some(Element::Mode(Mode::Translate)) => "Pan the view with a left drag",
            Some(Element::Mode(Mode::Scale)) => "Zoom with a vertical left drag",
            _ => match self.active_mode() {
                Mode::Translate => "Drag to pan   Scroll to zoom   F to fit",
                Mode::Scale => "Drag up to zoom in   Middle drag to pan   F to fit",
                Mode::PartSelect => "Drag to select   Ctrl/Cmd+drag to orbit   Scroll to zoom",
                Mode::Rotate => "Drag to orbit   Middle drag to pan   Scroll to zoom",
            },
        }
    }

    pub(crate) fn release(&mut self) {
        self.capture = None;
        self.hover = None;
        self.cube = None;
    }

    pub fn cancel_turn(&mut self) {
        if let Some(cube) = &mut self.cube {
            cube.cancel_turn();
        }
    }

    pub(crate) fn advance(&mut self, camera: &mut OrbitCamera) -> bool {
        self.cube.as_mut().is_some_and(|cube| cube.advance(camera))
    }

    /// Advance an animated snap using the host frame clock.
    pub fn step(&mut self, camera: &mut OrbitCamera, seconds: f32) -> bool {
        self.cube
            .as_mut()
            .is_some_and(|cube| cube.step(camera, seconds))
    }

    /// Let custom renderers route only the overlay events to the viewer.
    pub fn control_at(&self, rect: Rect, p: Point) -> Option<Element> {
        Layout::new(rect, self.display)?.hit(p)
    }

    /// Draw only the controls over a host-provided scene.
    pub fn paint(&mut self, ctx: &mut dyn DrawCtx, rect: Rect, camera: &OrbitCamera) {
        let Some(layout) = Layout::new(rect, self.display) else {
            return;
        };
        ctx.save();
        ctx.translate(layout.cube.x, layout.cube.y);
        self.cube
            .get_or_insert_with(Default::default)
            .paint(ctx, camera, layout.cube);
        ctx.restore();
        if layout.ring {
            icons::bands(
                ctx,
                Point::new(
                    layout.cube.x + layout.cube.width / 2.,
                    layout.cube.y + layout.cube.height / 2.,
                ),
            );
            for item in BUTTONS {
                let active = match item {
                    Element::Mode(m) => self.active_mode() == m,
                    Element::Projection => camera.projection == Projection::Perspective,
                    Element::Turntable => camera.orbit_mode == OrbitMode::Turntable,
                    _ => false,
                };
                icons::button(
                    ctx,
                    layout.center(item),
                    item,
                    active,
                    self.hover == Some(item),
                );
            }
        }
    }

    fn hover(&mut self, item: Option<Element>) {
        if self.hover != item {
            self.hover = item;
            request_draw();
        }
    }

    fn cube_event(&mut self, camera: &mut OrbitCamera, bounds: Rect, event: &Event) {
        let mut local = event.clone();
        if let Event::MouseDown { pos, .. }
        | Event::MouseMove { pos }
        | Event::MouseUp { pos, .. } = &mut local
        {
            pos.x -= bounds.x;
            pos.y -= bounds.y;
        }
        self.cube
            .get_or_insert_with(Default::default)
            .on_event(camera, bounds, &local);
    }
}

impl MeshViewer {
    /// The rectangle must match the one passed to paint, in the host widget's coordinates.
    pub fn on_navigation_event(&mut self, rect: Rect, event: &Event) -> EventResult {
        let nav = &mut self.navigation;
        let layout = Layout::new(rect, nav.display);
        let hit = |p| layout.as_ref().and_then(|l| l.hit(p));
        match *event {
            Event::MouseDown {
                pos,
                button,
                modifiers,
            } if rect.contains(pos) => {
                let control = layout
                    .as_ref()
                    .filter(|_| button == MouseButton::Left)
                    .and_then(|l| l.hit(pos).map(|item| (l.cube, item)));
                if let Some((bounds, item)) = control {
                    nav.capture = Some(if item == Element::TumbleCube {
                        nav.cube_event(&mut self.camera, bounds, event);
                        Capture::Cube(bounds)
                    } else {
                        Capture::Button(item)
                    });
                } else {
                    let keys = PressKeys::new(button, modifiers);
                    if button == MouseButton::Left
                        && !keys.control
                        && agg_gui::event::is_double_click()
                    {
                        self.home();
                    } else if nav.begin_scene_drag(pos, keys) == Mode::PartSelect {
                        return EventResult::Ignored;
                    }
                }
            }
            Event::MouseMove { pos } => match nav.capture {
                Some(Capture::Scene(last, mode)) => {
                    nav.capture = Some(Capture::Scene(pos, mode));
                    let d = Point::new(pos.x - last.x, pos.y - last.y);
                    if mode == Mode::Scale {
                        self.camera.zoom((-d.y as f32 * 0.01).exp());
                        self.camera.radius = self.camera.radius.min(500.);
                        self.fitted = false;
                    } else {
                        self.drag(d, rect.height, mode == Mode::Translate);
                    }
                }
                Some(Capture::Cube(bounds)) => {
                    nav.cube_event(&mut self.camera, bounds, event);
                    self.fitted = false;
                }
                other => {
                    let item = hit(pos);
                    if let Some(l) = layout {
                        if item == Some(Element::TumbleCube)
                            || nav.hover == Some(Element::TumbleCube)
                        {
                            nav.cube_event(&mut self.camera, l.cube, event);
                        }
                    }
                    nav.hover(item);
                    if other.is_none() {
                        return EventResult::Ignored;
                    }
                }
            },
            Event::MouseUp { pos, .. } => match nav.capture.take() {
                Some(Capture::Cube(bounds)) => nav.cube_event(&mut self.camera, bounds, event),
                Some(Capture::Button(item)) if hit(pos) == Some(item) => match item {
                    Element::Mode(mode) => nav.mode = mode,
                    Element::Home => self.home(),
                    Element::ZoomToSelection => self.frame_model(),
                    Element::Projection => ViewAction::Ortho.apply(self),
                    Element::Turntable => ViewAction::Trackball.apply(self),
                    _ => {}
                },
                None => return EventResult::Ignored,
                _ => {}
            },
            Event::MouseWheel { pos, delta_y, .. } if rect.contains(pos) => self.zoom(delta_y),
            Event::MouseLeave | Event::MouseCaptureLost | Event::FocusLost => {
                nav.hover(None);
                if !matches!(event, Event::MouseLeave) {
                    nav.capture = None;
                }
                if let Some(cube) = &mut nav.cube {
                    cube.on_event(&mut self.camera, Rect::default(), event);
                }
                return EventResult::Ignored;
            }
            _ => return EventResult::Ignored,
        }
        request_draw();
        EventResult::Consumed
    }
}

#[cfg(test)]
mod tests;
