//! Shared 3D viewport for AGG applications. Editors supply a custom scene
//! renderer. For a standalone triangle preview use MeshViewer.
pub mod camera;
mod decode;
pub use decode::{decode_mesh, mesh_extension, model_format};
pub mod lighting;
mod mesh;
pub mod navigation;
mod options;
pub mod peel;
pub use options::{AntiAliasing, RenderOptions, ViewAction};
mod render;
pub mod viewport;
pub use mesh::{MeshViewer, TriangleMesh};

/// Z-up CAD home view in turns, yaw about world Z then tilt about screen X.
pub const HOME_YAW: f64 = -1.0 / 16.0;
pub const HOME_TILT: f64 = 0.19;

/// The zoom steps one wheel event of `notches` (agg-gui's wheel delta) makes: at most one either
/// way, the sign kept, anything smaller unchanged. A non-finite delta is no zoom.
///
/// agg-gui's notches are scroll distance. A desktop wheel detent is exactly one, but a browser
/// reports one detent as 100 CSS px (Chrome, Edge, Safari: 2.5 notches) or 3 lines (Firefox: 3),
/// so a scroll view scrolls as far as the browser means. A zoom step is per detent, so a whole
/// event counts as one step at most and a detent zooms as far in the browser as on the desktop.
/// A trackpad's or a pinch's events are fractions of a notch and still zoom proportionally.
pub fn wheel_zoom_notches(notches: f64) -> f64 {
    if !notches.is_finite() {
        return 0.0;
    }
    notches.clamp(-1.0, 1.0)
}
