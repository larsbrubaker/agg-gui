//! Draw the axes and bed with the same camera, gesture routing and HUD as
//! the mesh viewers. Only the wire drawing is specific to this demo.

use agg_gui::{Color, DrawCtx, Event, EventResult, Point, Rect, Size, Widget};
use agg_view3d::{
    camera::{mul4, transform_point4, Projection},
    MeshViewer,
};

struct AxesView {
    bounds: Rect,
    viewer: MeshViewer,
    children: Vec<Box<dyn Widget>>,
}

impl AxesView {
    fn viewport(&self) -> Rect {
        Rect::new(0., 0., self.bounds.width, self.bounds.height)
    }
}

impl Widget for AxesView {
    fn type_name(&self) -> &'static str {
        "TumbleCubeDemoView"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }

    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    fn layout(&mut self, available: Size) -> Size {
        self.bounds.width = available.width;
        self.bounds.height = available.height;
        available
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let rect = self.viewport();
        let Some(aspect) = self.viewer.prepare_camera(rect) else {
            return;
        };
        let camera = &self.viewer.camera;
        let matrix = mul4(&camera.projection_matrix(aspect), &camera.view_matrix());
        let (w, h) = (rect.width, rect.height);
        ctx.set_fill_color(ctx.visuals().panel_fill);
        ctx.begin_path();
        ctx.rect(0., 0., w, h);
        ctx.fill();
        let project = |p: [f32; 3]| {
            // Keep the bed corners inside the unit sphere used by Fit.
            let [x, y, _, depth] =
                transform_point4(&matrix, p.map(|v| v * std::f32::consts::FRAC_1_SQRT_2));
            if depth < camera.near {
                return None;
            }
            Some(Point::new(
                w * (0.43 + 0.5 * f64::from(x / depth)),
                h * (0.45 + 0.5 * f64::from(y / depth)),
            ))
        };
        let line = |ctx: &mut dyn DrawCtx, a, b| {
            if let (Some(a), Some(b)) = (project(a), project(b)) {
                ctx.begin_path();
                ctx.move_to(a.x, a.y);
                ctx.line_to(b.x, b.y);
                ctx.stroke();
            }
        };
        ctx.set_line_width(1.5);
        ctx.set_stroke_color(ctx.visuals().text_dim);
        let bed = [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]];
        for i in 0..4 {
            line(ctx, bed[i], bed[(i + 1) % 4]);
        }
        let axes = [
            ([1.2, 0.0, 0.0], Color::rgb(0.85, 0.2, 0.2)),
            ([0.0, 1.2, 0.0], Color::rgb(0.2, 0.7, 0.25)),
            ([0.0, 0.0, 1.2], Color::rgb(0.25, 0.4, 0.95)),
        ];
        ctx.set_line_width(3.0);
        for (tip, color) in axes {
            ctx.set_stroke_color(color);
            line(ctx, [0.; 3], tip);
        }
        self.viewer.navigation.paint(ctx, rect, camera);
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        self.viewer.on_navigation_event(self.viewport(), event)
    }
}

pub fn tumble_cube_demo() -> Box<dyn Widget> {
    let mut viewer = MeshViewer::default();
    viewer.camera.projection = Projection::Orthographic;
    viewer.home();
    Box::new(AxesView {
        bounds: Rect::default(),
        viewer,
        children: Vec::new(),
    })
}

#[test]
fn axes_view_accepts_mattercad_scene_gestures() {
    use agg_gui::{Modifiers, MouseButton};
    let mut demo = tumble_cube_demo();
    demo.layout(Size::new(480., 360.));
    let pos = Point::new(80., 90.);
    for (shift, alt) in [(false, false), (true, false), (false, true)] {
        let button = MouseButton::Left;
        let modifiers = Modifiers {
            meta: true,
            shift,
            alt,
            ctrl: false,
        };
        assert!(demo
            .on_event(&Event::MouseDown {
                pos,
                button,
                modifiers
            })
            .is_consumed());
        assert!(demo
            .on_event(&Event::MouseMove {
                pos: Point::new(98., 110.)
            })
            .is_consumed());
        assert!(demo
            .on_event(&Event::MouseUp {
                pos,
                button,
                modifiers: Modifiers::default()
            })
            .is_consumed());
    }
}
