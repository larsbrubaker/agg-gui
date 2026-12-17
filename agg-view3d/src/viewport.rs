//! Map AGG widget coordinates to a wgpu viewport, preserving the unclipped projection.
use agg_gui::{DrawCtx, Rect};
use agg_gui_wgpu::{SharedCustomRenderer, WgpuGfxCtx};

/// Insert the scene between the widget background and its overlays. Returns
/// false on a software context so the host can draw its own fallback.
pub fn paint_scene(ctx: &mut dyn DrawCtx, bounds: Rect, scene: SharedCustomRenderer) -> bool {
    let t = ctx.transform();
    let Some(gpu) = ctx
        .as_any_mut()
        .and_then(|any| any.downcast_mut::<WgpuGfxCtx>())
    else {
        return false;
    };
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for x in [bounds.x, bounds.x + bounds.width] {
        for mut y in [bounds.y, bounds.y + bounds.height] {
            let mut px = x;
            t.transform(&mut px, &mut y);
            min = (min.0.min(px), min.1.min(y));
            max = (max.0.max(px), max.1.max(y));
        }
    }
    gpu.push_custom_render(scene, Rect::new(min.0, min.1, max.0 - min.0, max.1 - min.1));
    true
}

/// Where and how the viewport draws in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportLayout {
    /// wgpu viewport: the widget rect clipped to the target, top-down pixels.
    pub viewport: [u32; 4],
    /// Scissor: the viewport further clipped by the parent clip.
    pub scissor: [u32; 4],
    /// Clip-space correction `(sx, sy, tx, ty)`: `x' = sx*x + tx*w`, `y' = sy*y + ty*w`. Maps
    /// NDC over the full widget rect onto NDC over `viewport`. Identity when nothing is clipped.
    pub correction: [f64; 4],
}

impl ViewportLayout {
    /// Layout for a Y-up widget `rect` on a `target`-sized attachment with agg-gui-wgpu's
    /// Y-up `parent_clip`. `None` when nothing is visible.
    pub fn new(rect: Rect, target: (u32, u32), parent_clip: Option<[i32; 4]>) -> Option<Self> {
        let viewport = top_down_pixel_rect(rect, target)?;
        let scissor = match parent_clip {
            Some(clip) => intersect(viewport, clip_to_top_down(clip, target.1))?,
            None => viewport,
        };
        let (fx, fy, fw, fh) = (
            rect.x,
            target.1 as f64 - (rect.y + rect.height),
            rect.width,
            rect.height,
        );
        if fw <= 0.0 || fh <= 0.0 {
            return None;
        }
        let [vx, vy, vw, vh] = viewport.map(f64::from);
        // pixel_x = fx + (ndc_f + 1)/2 * fw = vx + (ndc_v + 1)/2 * vw, solved for ndc_v; same for
        // y with NDC pointing up and pixels pointing down.
        let sx = fw / vw;
        let tx = (2.0 * (fx - vx) + fw) / vw - 1.0;
        let sy = fh / vh;
        let ty = 1.0 - (2.0 * (fy - vy) + fh) / vh;
        Some(Self {
            viewport,
            scissor,
            correction: [sx, sy, tx, ty],
        })
    }
}

/// Integer `[x, y, w, h]` in wgpu top-down pixels for a Y-up `rect` on a target, clipped to the
/// target. `None` when nothing is left.
pub fn top_down_pixel_rect(rect: Rect, target: (u32, u32)) -> Option<[u32; 4]> {
    let (tw, th) = (target.0 as f64, target.1 as f64);
    let x0 = rect.x.floor().max(0.0);
    let x1 = (rect.x + rect.width).ceil().min(tw);
    let y0 = (th - (rect.y + rect.height)).floor().max(0.0);
    let y1 = (th - rect.y).ceil().min(th);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some([x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

/// agg-gui-wgpu workaround: `WgpuCustomRenderCtx::parent_clip` is documented as top-down but
/// stored Y-up (`[x, y_bottom, w, h]`, see agg-gui-wgpu `ctx_core::compute_scissor`); colmap-rust
/// found treating it as top-down cut the viewport's bottom strip. Flip it here until agg-gui
/// settles the convention.
pub fn clip_to_top_down(clip: [i32; 4], target_h: u32) -> [i32; 4] {
    let [x, y_bottom, w, h] = clip;
    [x, target_h as i32 - (y_bottom + h), w, h]
}

/// Intersect two `[x, y, w, h]` rects.
fn intersect(a: [u32; 4], b: [i32; 4]) -> Option<[u32; 4]> {
    let bx0 = b[0].max(0) as u32;
    let by0 = b[1].max(0) as u32;
    let bx1 = (b[0] + b[2]).max(0) as u32;
    let by1 = (b[1] + b[3]).max(0) as u32;
    let x0 = a[0].max(bx0);
    let y0 = a[1].max(by0);
    let x1 = (a[0] + a[2]).min(bx1);
    let y1 = (a[1] + a[3]).min(by1);
    (x1 > x0 && y1 > y0).then(|| [x0, y0, x1 - x0, y1 - y0])
}
