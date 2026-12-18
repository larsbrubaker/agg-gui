//! The same labelled, GPU-backed cube works with either a host trackball
//! or an OrbitCamera borrowed for one event or frame at a time.
use super::{TumbleCubeCamera, TumbleCubeStyle, TUMBLE_CUBE_CONTROL_NAME};
use crate::camera::OrbitCamera;
use agg_gui::{
    animation::request_draw,
    clock,
    text::Font,
    widgets::tumble_cube::{bundled_label_font, math::Mat3, TumbleCube},
    DrawCtx, Event, EventResult, Point, Rect, Widget,
};
use glam::Quat;
use std::{cell::RefCell, rc::Rc, sync::Arc};

pub fn tumble_cube(
    camera: Rc<RefCell<dyn TumbleCubeCamera>>,
    style: TumbleCubeStyle,
    label_font: Arc<Font>,
) -> TumbleCube {
    TumbleCube::new_with_label_font(camera, label_font)
        .with_style(style)
        .with_gpu_renderer(Box::new(agg_gui_wgpu::WgpuTumbleCubeRenderer::new()))
        .with_name(TUMBLE_CUBE_CONTROL_NAME)
}

// A row-vector world-to-view rotation has the same entries as the
// column-vector camera-to-world rotation. glam stores columns first.
fn rotation(q: Quat) -> Mat3 {
    glam::Mat3::from_quat(q)
        .transpose()
        .to_cols_array_2d()
        .map(|c| c.map(f64::from))
}

fn orientation(m: Mat3) -> Quat {
    let cols = m.map(|c| c.map(|x| x as f32));
    Quat::from_mat3(&glam::Mat3::from_cols_array_2d(&cols).transpose()).normalize()
}

#[derive(Default)]
struct Driver {
    view: Quat,
    last: Option<Point>,
    delta: Option<Point>,
    target: Option<Quat>,
}

impl TumbleCubeCamera for Driver {
    fn view_rotation(&self) -> Mat3 {
        rotation(self.view)
    }
    fn begin_rotate(&mut self, p: Point) {
        self.last = Some(p);
    }
    fn rotate(&mut self, p: Point) {
        if let Some(last) = self.last.replace(p) {
            self.delta = Some(Point::new(p.x - last.x, p.y - last.y));
        }
    }
    fn end_rotate(&mut self) {
        self.last = None;
    }
    fn animate_rotation(&mut self, target: Mat3) {
        self.target = Some(orientation(target));
    }
}

struct Turn {
    from: Quat,
    to: Quat,
    elapsed: f32,
    last: std::time::Duration,
}

/// A navigation cube for a viewport that owns its orbit camera. Events
/// and paint use cube-local coordinates. Advance before drawing the scene.
pub struct OrbitCube {
    cube: TumbleCube,
    driver: Rc<RefCell<Driver>>,
    turn: Option<Turn>,
}

impl Default for OrbitCube {
    fn default() -> Self {
        let driver = Rc::new(RefCell::new(Driver::default()));
        let font = agg_gui::font_settings::current_system_font().unwrap_or_else(bundled_label_font);
        Self {
            cube: tumble_cube(driver.clone(), Default::default(), font),
            driver,
            turn: None,
        }
    }
}

impl OrbitCube {
    /// Orient to a labelled face, edge or corner using the same convention as a click.
    pub fn orient_to_hit(
        &mut self,
        camera: &OrbitCamera,
        hit: agg_gui::widgets::tumble_cube::HitData,
    ) {
        if let Some(target) = agg_gui::widgets::tumble_cube::orient::target_rotation(&hit) {
            self.animate_to(camera, orientation(target));
        }
    }

    pub fn animate_to(&mut self, camera: &OrbitCamera, to: Quat) {
        self.turn = Some(Turn {
            from: camera.orientation,
            to,
            elapsed: 0.,
            last: clock::since(clock::epoch()),
        });
        request_draw();
    }

    pub fn animating(&self) -> bool {
        self.turn.is_some()
    }
    pub fn cancel_turn(&mut self) {
        self.turn = None;
    }

    /// Returns true when this frame advanced the camera, including the final frame.
    pub fn advance(&mut self, camera: &mut OrbitCamera) -> bool {
        let Some(turn) = &self.turn else { return false };
        self.step(
            camera,
            clock::since(clock::epoch())
                .saturating_sub(turn.last)
                .as_secs_f32(),
        )
    }

    pub fn step(&mut self, camera: &mut OrbitCamera, seconds: f32) -> bool {
        let Some(turn) = &mut self.turn else {
            return false;
        };
        turn.last = clock::since(clock::epoch());
        turn.elapsed += seconds;
        let t = (turn.elapsed / 0.25).clamp(0., 1.);
        camera.orientation = turn.from.slerp(turn.to, t * t * (3. - 2. * t)).normalize();
        if t >= 1. {
            self.turn = None;
        }
        request_draw();
        true
    }

    pub fn paint(&mut self, ctx: &mut dyn DrawCtx, camera: &OrbitCamera, bounds: Rect) {
        self.driver.borrow_mut().view = camera.orientation;
        self.cube.set_bounds(bounds);
        self.cube.paint(ctx);
    }

    pub fn on_event(
        &mut self,
        camera: &mut OrbitCamera,
        bounds: Rect,
        event: &Event,
    ) -> EventResult {
        self.cube.set_bounds(bounds);
        self.driver.borrow_mut().view = camera.orientation;
        if matches!(event, Event::MouseDown { .. }) {
            self.cancel_turn();
        }
        let result = self.cube.on_event(event);
        let mut driver = self.driver.borrow_mut();
        if let Some(d) = driver.delta.take() {
            camera.orbit_drag(-d.x as f32 * 0.005, d.y as f32 * 0.005);
        }
        let target = driver.target.take();
        drop(driver);
        if let Some(to) = target {
            self.animate_to(camera, to);
        }
        result
    }
}
