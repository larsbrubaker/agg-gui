//! The blits of an [`SsaaFramebuffer`]: compositing its colour onto a 2-D
//! render target through the shared textured-quad pipelines, at 1× / 2×
//! (one bilinear tap), 3× and 4× (box downsamples), or at a factor chosen at
//! runtime, plus the scissor and pixel-rect arithmetic each blit uses.
//!
//! Pulled in via `#[path]` as the `blit` child module of `ssaa.rs` so it can
//! reach the framebuffer's private colour target, sampler and bind groups
//! (`ssaa_blit_binds.rs`). How blits share one encoder, and who destroys a
//! blit's per-draw buffers, is in `ssaa.rs`'s header.

use super::SsaaFramebuffer;
use crate::custom_render::WgpuCustomRenderCtx;
use crate::pipelines::{TexUniforms, WgpuPipelines};
use agg_gui::geometry::Rect;

impl SsaaFramebuffer {
    /// Composite the framebuffer's colour onto `target_view`'s `dst_rect`
    /// (Y-up screen-space pixels of the target).  Uses the shared 2-D
    /// textured-quad pipeline with a premultiplied blend
    /// (`One / OneMinusSrcAlpha`): content drawn with straight-alpha
    /// blending into a transparent-cleared framebuffer is premultiplied, so
    /// it composites once, and transparent pixels (where the widget didn't
    /// render) preserve the 2-D content underneath.
    ///
    /// At ≥4× linear minification (e.g. SSAA 16×) a single bilinear tap
    /// only reads 4 of the 16 source texels per output pixel; in that case
    /// use [`Self::blit_downsample_4x_to`] instead.  This base `blit_to`
    /// always runs the single-tap pipeline — fine for 1× / 2× / 3×
    /// minification (perfect 2×2 box at 2×).
    ///
    /// `parent_clip` is intersected with `dst_rect` to set the pass scissor —
    /// pass the framework scissor that was active when the widget called
    /// `gl_paint` / pushed its draw command.
    ///
    /// Each blit keeps its own uniforms while one submission holds fewer
    /// than 256 blits of this framebuffer: see
    /// [Blits recorded into one encoder](crate::ssaa#blits-recorded-into-one-encoder).
    // Public API: the signature is shared with downstream callers.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_to(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
        dst_rect: Rect,
        parent_clip: Option<[i32; 4]>,
        pipelines: &WgpuPipelines,
    ) {
        self.blit_to_inner(
            device,
            queue,
            encoder,
            target_view,
            target_size,
            dst_rect,
            parent_clip,
            &pipelines.tex_pipeline,
            pipelines,
            None,
            &mut drop,
        );
    }

    /// 3×3-box downsample variant of [`Self::blit_to`].  Use when the
    /// framebuffer is exactly 3× the linear size of `dst_rect` (SSAA 9×):
    /// runs `tex_downsample_3x_pipeline` so all 9 source texels under each
    /// output pixel contribute equally.  A single bilinear tap at 3×
    /// minification reads only the corner 2×2 block (4 of 9 texels) and
    /// entirely skips one row + one column — visually close to no AA at
    /// all — so 3× SSAA *needs* this dedicated pipeline to be worth its
    /// pixel cost.
    ///
    /// Each blit keeps its own uniforms while one submission holds fewer
    /// than 256 blits of this framebuffer: see
    /// [Blits recorded into one encoder](crate::ssaa#blits-recorded-into-one-encoder).
    // Public API: the signature is shared with downstream callers.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_downsample_3x_to(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
        dst_rect: Rect,
        parent_clip: Option<[i32; 4]>,
        pipelines: &WgpuPipelines,
    ) {
        self.blit_to_inner(
            device,
            queue,
            encoder,
            target_view,
            target_size,
            dst_rect,
            parent_clip,
            &pipelines.tex_downsample_3x_pipeline,
            pipelines,
            None,
            &mut drop,
        );
    }

    /// 4×4-box downsample variant of [`Self::blit_to`].  Use when the
    /// framebuffer is exactly 4× the linear size of `dst_rect` (SSAA 16×):
    /// runs `tex_downsample_4x_pipeline` so all 16 source texels under each
    /// output pixel contribute equally, instead of the 4-of-16 you'd get
    /// from a single bilinear tap.
    ///
    /// Each blit keeps its own uniforms while one submission holds fewer
    /// than 256 blits of this framebuffer: see
    /// [Blits recorded into one encoder](crate::ssaa#blits-recorded-into-one-encoder).
    // Public API: the signature is shared with downstream callers.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_downsample_4x_to(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
        dst_rect: Rect,
        parent_clip: Option<[i32; 4]>,
        pipelines: &WgpuPipelines,
    ) {
        self.blit_to_inner(
            device,
            queue,
            encoder,
            target_view,
            target_size,
            dst_rect,
            parent_clip,
            &pipelines.tex_downsample_4x_pipeline,
            pipelines,
            None,
            &mut drop,
        );
    }

    /// Downsample by a factor chosen at **runtime**, dispatching to the
    /// pipeline that is correct for it.
    ///
    /// Consumers that pick their supersample factor per device — rather
    /// than baking one in at compile time — need this. A renderer
    /// running on both a desktop at device-pixel-ratio 1 and a phone at
    /// ratio 3 cannot use a fixed factor: the offscreen targets are
    /// sized `factor × device pixels`, so a constant 3× multiplies an
    /// already-tripled resolution and blows past both the memory budget
    /// and `max_texture_dimension_2d`. Such a consumer computes its
    /// factor from the device scale and limits, then hands it here.
    ///
    /// Mapping, per the analysis in the individual methods:
    ///
    /// | factor | pipeline                        | why                                |
    /// |--------|---------------------------------|------------------------------------|
    /// | 0, 1   | [`Self::blit_to`]               | identity — texel centres align     |
    /// | 2      | [`Self::blit_to`]               | one bilinear tap IS the 2×2 box    |
    /// | 3      | [`Self::blit_downsample_3x_to`] | 9 taps; bilinear misses 5 of 9     |
    /// | ≥4     | [`Self::blit_downsample_4x_to`] | 4 bilinear taps = 16-texel box     |
    ///
    /// Factors above 4 clamp to the 4× pipeline rather than erroring —
    /// it degrades gracefully (a partial box) instead of failing a
    /// frame, and no caller supersamples that far today.
    ///
    /// Each blit keeps its own uniforms while one submission holds fewer
    /// than 256 blits of this framebuffer: see
    /// [Blits recorded into one encoder](crate::ssaa#blits-recorded-into-one-encoder).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_downsample_to(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
        dst_rect: Rect,
        parent_clip: Option<[i32; 4]>,
        pipelines: &WgpuPipelines,
        factor: u32,
    ) {
        let pipeline = downsample_pipeline(pipelines, factor);
        self.blit_to_inner(
            device,
            queue,
            encoder,
            target_view,
            target_size,
            dst_rect,
            parent_clip,
            pipeline,
            pipelines,
            None,
            &mut drop,
        );
    }

    /// [`Self::blit_downsample_to`] onto a custom render pass's target, at
    /// its `screen_rect` inside its `parent_clip`, handing the blit's
    /// per-draw buffers to the context
    /// ([`WgpuCustomRenderCtx::retire_buffer`]), which destroys them right
    /// after the frame's submit. The blit to use from
    /// [`crate::WgpuCustomRender::render`]: it is safe however many times the
    /// framebuffer is drawn in one frame.
    pub fn blit_downsample_in(&self, ctx: &mut WgpuCustomRenderCtx<'_>, factor: u32) {
        let pipeline = downsample_pipeline(ctx.pipelines, factor);
        let retire = &mut *ctx.retire;
        self.blit_to_inner(
            ctx.device,
            ctx.queue,
            ctx.encoder,
            ctx.target_view,
            ctx.target_size,
            ctx.screen_rect,
            ctx.parent_clip,
            pipeline,
            ctx.pipelines,
            Some(ctx.submission),
            &mut |buffer| retire.retire_buffer(buffer),
        );
    }

    /// [`Self::blit_downsample_to`] for a caller that records into an
    /// encoder it submits itself: the blit's per-draw buffers go to
    /// `retire`, for the caller to destroy (`wgpu::Buffer::destroy`) once
    /// that encoder has been submitted, not before (that fails the submit).
    ///
    /// Each blit keeps its own uniforms while one submission holds fewer
    /// than 256 blits of this framebuffer: see
    /// [Blits recorded into one encoder](crate::ssaa#blits-recorded-into-one-encoder).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_downsample_retiring(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
        dst_rect: Rect,
        parent_clip: Option<[i32; 4]>,
        pipelines: &WgpuPipelines,
        factor: u32,
        retire: &mut dyn FnMut(wgpu::Buffer),
    ) {
        self.blit_to_inner(
            device,
            queue,
            encoder,
            target_view,
            target_size,
            dst_rect,
            parent_clip,
            downsample_pipeline(pipelines, factor),
            pipelines,
            None,
            retire,
        );
    }

    /// Blit through `pipeline`. `submission` is the custom render context's
    /// submission number for a `blit_downsample_in` blit and `None` for the
    /// others: how the blit picks its uniform slot (`ssaa_blit_binds.rs`).
    #[allow(clippy::too_many_arguments)]
    fn blit_to_inner(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_size: (u32, u32),
        dst_rect: Rect,
        parent_clip: Option<[i32; 4]>,
        pipeline: &wgpu::RenderPipeline,
        pipelines: &WgpuPipelines,
        submission: Option<u64>,
        retire: &mut dyn FnMut(wgpu::Buffer),
    ) {
        let [gl_x, gl_y, gl_w, gl_h] = pixel_rect(dst_rect);
        if gl_w <= 0 || gl_h <= 0 {
            return;
        }

        let Some(scissor) = blit_scissor([gl_x, gl_y, gl_w, gl_h], parent_clip, target_size) else {
            return;
        };

        let tex_uniforms = TexUniforms {
            resolution: [target_size.0 as f32, target_size.1 as f32],
            _pad: [0.0; 2],
            tint: [1.0, 1.0, 1.0, 1.0],
        };
        let ((tex_bg0, offset), tex_bg1) = {
            let mut binds = self.binds();
            let bg0 = binds.uniforms(device, queue, pipelines, submission, &tex_uniforms, retire);
            let bg1 = binds.texture(device, pipelines, &self.color.1, &self.blit_sampler);
            (bg0, bg1)
        };

        // Quad in target_view's Y-up local coords.  bl=v=1, tr=v=0 mirrors
        // the wgpu UV convention used elsewhere (e.g. `image_blit.rs`).
        let x0 = gl_x as f32;
        let y0 = gl_y as f32;
        let x1 = x0 + gl_w as f32;
        let y1 = y0 + gl_h as f32;
        let verts: [f32; 24] = [
            x0, y0, 0.0, 1.0, x1, y0, 1.0, 1.0, x1, y1, 1.0, 0.0, x0, y0, 0.0, 1.0, x1, y1, 1.0,
            0.0, x0, y1, 0.0, 0.0,
        ];
        let vb = crate::create_buffer_filled(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some("ssaa_blit_vb"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX,
            },
        );

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ssaa_blit_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(
            0.0,
            0.0,
            target_size.0 as f32,
            target_size.1 as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &tex_bg0, &[offset]);
        pass.set_bind_group(1, &tex_bg1, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.draw(0..6, 0..1);
        drop(pass);
        retire(vb);
    }
}

/// The downsample pipeline for a linear supersample `factor` (see
/// [`SsaaFramebuffer::blit_downsample_to`]).
fn downsample_pipeline(pipelines: &WgpuPipelines, factor: u32) -> &wgpu::RenderPipeline {
    match factor {
        0..=2 => &pipelines.tex_pipeline,
        3 => &pipelines.tex_downsample_3x_pipeline,
        _ => &pipelines.tex_downsample_4x_pipeline,
    }
}

/// The scissor `(x, y, w, h)` (wgpu's top-down pixels) for a blit to the whole-pixel rectangle
/// `dst` (`[x, y, w, h]`, Y-up) inside `parent_clip` (the same form, when there is one), on a
/// target `target_size` pixels; `None` when nothing of it is visible.
fn blit_scissor(
    dst: [i32; 4],
    parent_clip: Option<[i32; 4]>,
    target_size: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let [gl_x, gl_y, gl_w, gl_h] = dst;
    let (x0, y0, x1, y1) = match parent_clip {
        Some([px, py, pw, ph]) => (
            gl_x.max(px),
            gl_y.max(py),
            gl_x.saturating_add(gl_w).min(px.saturating_add(pw)),
            gl_y.saturating_add(gl_h).min(py.saturating_add(ph)),
        ),
        None => (
            gl_x,
            gl_y,
            gl_x.saturating_add(gl_w),
            gl_y.saturating_add(gl_h),
        ),
    };
    // Cut to the target too: wgpu refuses a scissor reaching past the render target, and that
    // throws away the whole frame. A full-window rect scaled by the device pixel ratio can land a
    // hair outside the target, which rounds out to a whole pixel.
    let (tw, th) = (target_size.0 as i32, target_size.1 as i32);
    let (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(tw), y1.min(th));
    let w = (x1 - x0).max(0);
    let h = (y1 - y0).max(0);
    let y_down = th - (y0 + h);
    let scissor = (x0 as u32, y_down as u32, w as u32, h as u32);
    (scissor.2 > 0 && scissor.3 > 0).then_some(scissor)
}

fn pixel_rect(rect: Rect) -> [i32; 4] {
    let x0 = rect.x.floor() as i32;
    let y0 = rect.y.floor() as i32;
    let x1 = (rect.x + rect.width).ceil() as i32;
    let y1 = (rect.y + rect.height).ceil() as i32;
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rect_inside_the_target_is_its_own_scissor_flipped_top_down() {
        assert_eq!(
            blit_scissor([10, 20, 30, 40], None, (100, 100)),
            Some((10, 40, 30, 40))
        );
    }

    #[test]
    fn a_clip_cuts_the_rect() {
        let clip = Some([0, 0, 25, 100]);
        assert_eq!(
            blit_scissor([10, 20, 30, 40], clip, (100, 100)),
            Some((10, 40, 15, 40))
        );
        assert_eq!(
            blit_scissor([10, 20, 30, 40], Some([50, 0, 10, 10]), (100, 100)),
            None
        );
    }

    /// A full-window widget whose rect, scaled by the device pixel ratio, lands a hair outside
    /// the target (-0.0001 rounds out to a whole pixel) must still blit: wgpu rejects a scissor
    /// that is not inside the render target, and that loses the whole frame.
    #[test]
    fn a_rect_overhanging_the_target_is_cut_to_it() {
        // pixel_rect of (-0.0001, -0.0001, 750.0002, 1624.0002) is [-1, -1, 752, 1626].
        let s = blit_scissor([-1, -1, 752, 1626], None, (750, 1624)).expect("visible");
        assert_eq!(s, (0, 0, 750, 1624));
        let s = blit_scissor([700, 1600, 100, 100], None, (750, 1624)).expect("visible");
        assert_eq!(s, (700, 0, 50, 24));
        assert_eq!(blit_scissor([800, 0, 10, 10], None, (750, 1624)), None);
    }

    #[test]
    fn pixel_rect_covers_fractional_physical_extent() {
        let rect = Rect::new(10.25, 20.5, 16.5, 10.25);
        assert_eq!(pixel_rect(rect), [10, 20, 17, 11]);
    }
}
