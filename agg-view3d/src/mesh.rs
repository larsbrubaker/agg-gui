use crate::{camera::OrbitCamera, render::Renderer, viewport::paint_scene, wheel_zoom_notches};
use agg_gui::{DrawCtx, Point, Rect};
use glam::{Mat4, Vec3};
use std::{cell::RefCell, rc::Rc};

/// Triangle soup for inspection, including open and non-manifold surfaces.
/// Normalize once at load time so the same depth range works at any model scale.
pub struct TriangleMesh {
    pub(crate) vertices: Vec<[f32; 3]>,
    // Extents along the home camera axes, computed once on the loading thread.
    home_extent: Vec3,
}

impl TriangleMesh {
    pub fn new(mut vertices: Vec<[f32; 3]>) -> Result<Self, &'static str> {
        if vertices.is_empty() || !vertices.len().is_multiple_of(3) {
            return Err("No complete triangles");
        }
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for &p in &vertices {
            let v = Vec3::from(p);
            if !v.is_finite() {
                return Err("Non-finite vertex");
            }
            lo = lo.min(v);
            hi = hi.max(v);
        }
        let center = (lo + hi) * 0.5;
        let radius = (hi - lo).length() * 0.5;
        if !radius.is_finite() || radius <= 0. || !center.is_finite() {
            return Err("Invalid model bounds");
        }
        let rotation = OrbitCamera::default().orientation.conjugate();
        let mut home_extent = Vec3::ZERO;
        for p in &mut vertices {
            let v = (Vec3::from(*p) - center) / radius;
            home_extent = home_extent.max((rotation * v).abs());
            *p = v.to_array();
        }
        Ok(Self {
            vertices,
            home_extent,
        })
    }

    pub fn triangles(&self) -> usize {
        self.vertices.len() / 3
    }
}

/// Interactive view for a single mesh. Forward pointer events (including
/// captured moves and releases) to [Self::on_navigation_event].
#[derive(Default)]
pub struct MeshViewer {
    pub camera: OrbitCamera,
    pub navigation: crate::navigation::Navigation,
    pub wireframe: bool,
    pub options: crate::RenderOptions,
    scene: Rc<RefCell<Renderer>>,
    aspect: f32,
    pub(crate) fitted: bool,
    home_extent: Option<Vec3>,
}

impl MeshViewer {
    /// Release device allocations for an inactive view. The next paint restores them.
    pub fn release_gpu(&mut self) {
        self.navigation.release();
        self.scene.borrow_mut().release_gpu();
    }

    pub fn set_mesh(&mut self, mesh: Option<TriangleMesh>) {
        self.home_extent = mesh.as_ref().map(|m| m.home_extent);
        self.scene.borrow_mut().replace(mesh);
        self.home();
    }

    pub fn home(&mut self) {
        self.navigation.cancel_turn();
        self.camera = OrbitCamera {
            near: 0.002,
            far: 1000.,
            projection: self.camera.projection,
            orbit_mode: self.camera.orbit_mode,
            ..OrbitCamera::default()
        };
        self.fit();
    }

    /// The preview has one normalized model, enclosed in the unit sphere.
    pub fn frame_model(&mut self) {
        self.navigation.cancel_turn();
        self.camera.center = [0.; 3];
        let tan = (self.camera.fov_y * 0.5).tan() * self.aspect.clamp(0.01, 1.);
        self.camera.radius = (1. + (1.12 / tan).powi(2)).sqrt();
        self.fitted = false;
    }

    fn fit(&mut self) {
        let tan = (self.camera.fov_y * 0.5).tan();
        let aspect = self.aspect.max(0.01);
        let extent = self.home_extent.unwrap_or(Vec3::ONE);
        // Allow for the nearest surface in perspective. Framing the projected
        // bounds keeps flat parts readable in wide windows.
        let height = extent.y.max(extent.x / aspect);
        self.camera.radius = (extent.z + height * 1.12 / tan).max(1.05);
        self.fitted = true;
    }

    pub fn drag(&mut self, delta: Point, height: f64, pan: bool) {
        if height < 1. {
            return;
        }
        let (dx, dy) = (delta.x as f32, delta.y as f32);
        if pan {
            let scale = self
                .camera
                .world_units_per_pixel_at(self.camera.center, height as f32);
            self.camera.pan(dx * scale, dy * scale);
        } else {
            let speed = 4. / height as f32;
            self.camera.orbit_drag(-dx * speed, dy * speed);
        }
        self.fitted = false;
    }

    pub fn zoom(&mut self, notches: f64) {
        let step = wheel_zoom_notches(notches);
        if step != 0. {
            self.camera.zoom(1.2_f32.powf(-step as f32));
            self.camera.radius = self.camera.radius.min(500.);
            self.fitted = false;
        }
    }

    /// Update framing and cube animation before drawing a host-provided scene.
    /// Returns the viewport aspect ratio, or None for an empty viewport.
    pub fn prepare_camera(&mut self, rect: Rect) -> Option<f32> {
        if rect.width < 1. || rect.height < 1. {
            return None;
        }
        let aspect = (rect.width / rect.height) as f32;
        if self.aspect != aspect {
            self.aspect = aspect;
            if self.fitted {
                self.fit();
            }
        }
        if self.navigation.advance(&mut self.camera) {
            self.fitted = false;
        }
        Some(aspect)
    }

    pub fn paint(&mut self, ctx: &mut dyn DrawCtx, rect: Rect) -> bool {
        let Some(aspect) = self.prepare_camera(rect) else {
            return false;
        };
        // Tight planes keep depth differences larger than the peel bias on thin parts.
        let mut camera = self.camera.clone();
        let view = Mat4::from_cols_array(&camera.view_matrix());
        let depth = -view.w_axis.z;
        camera.near = (depth - 1.01).max(camera.near);
        camera.far = (depth + 1.01).max(camera.near + 0.01);
        let proj = Mat4::from_cols_array(&camera.projection_matrix(aspect));
        let mut scene = self.scene.borrow_mut();
        scene.uniform[..4].copy_from_slice(&(proj * view).to_cols_array_2d());
        scene.uniform[4..8].copy_from_slice(&view.to_cols_array_2d());
        scene.uniform[8] = [
            self.wireframe as u8 as f32,
            0.,
            0.,
            self.options.lighting.is_some() as u8 as f32,
        ];
        scene.uniform[9] = self.options.color;
        let lights = crate::lighting::light_uniform(&self.options.lighting.unwrap_or_default());
        scene.uniform[10..18].copy_from_slice(bytemuck::cast_slice(&lights));
        scene.uniform[18][..3].copy_from_slice(&self.options.background);
        scene.options = self.options;
        drop(scene);
        if !paint_scene(ctx, rect, self.scene.clone()) {
            return false;
        }
        self.navigation.paint(ctx, rect, &self.camera);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_rejects_invalid_meshes() {
        let mesh = TriangleMesh::new(vec![[5., 0., 0.], [15., 0., 0.], [5., 10., 0.]]).unwrap();
        assert!(mesh
            .vertices
            .iter()
            .all(|&p| Vec3::from(p).length() <= 1.0001));
        assert!(TriangleMesh::new(vec![[f32::NAN; 3]; 3]).is_err());
        assert!(TriangleMesh::new(vec![[0.; 3]; 3]).is_err());
        assert!(TriangleMesh::new(vec![[0.; 3]; 2]).is_err());
    }

    #[test]
    fn portrait_fit_and_zoom() {
        let mut view = MeshViewer {
            aspect: 0.4,
            ..Default::default()
        };
        view.home();
        let r = view.camera.radius;
        assert!(r * (view.camera.fov_y * 0.5).tan() * view.aspect > 1.);
        view.zoom(3.);
        assert_eq!(view.camera.radius, r * 1.2_f32.powf(-1.));
        view.home();
        assert_eq!(view.camera.radius, r);
    }
}
