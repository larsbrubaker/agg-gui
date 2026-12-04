//! Re-usable off-screen **SSAA** framebuffer for widgets that need 3-D / GPU
//! rendering with antialiasing.
//!
//! # Why SSAA, not MSAA
//!
//! WebGPU's spec only guarantees `{1, 4}` for hardware MSAA sample counts on
//! arbitrary renderable formats; `8` / `16` need adapter-specific opt-in
//! features and can be silently absent on the WebGL2 backend.  Supersampling
//! sidesteps that: render into an oversized single-sample texture and
//! bilinear-downsample on composite.  Works on every adapter, and the
//! sample-count granularity is whatever linear-scale you can pay for in
//! pixels (`2² = 4`, `3² = 9`, `4² = 16`, ...).
//!
//! # Pattern
//!
//! A widget allocates an [`SsaaFramebuffer`] sized to **scale × on-screen**
//! pixels, renders into it through its own pipeline (configured for
//! `sample_count = 1`), then calls [`SsaaFramebuffer::blit_to`] which
//! composites the downsampled colour onto the active 2-D render target via
//! the shared `tex_pipeline`.
//!
//! The framebuffer's colour is treated as **premultiplied**: drawing with a
//! straight-alpha blend (`SrcAlpha / OneMinusSrcAlpha`, alpha
//! `One / OneMinusSrcAlpha`) over a transparent clear leaves premultiplied
//! texels, and the composite blends them `One / OneMinusSrcAlpha`.
//!
//! Resolving into a private same-size texture and then alpha-blending it
//! into the target through a textured quad means pixels the widget didn't
//! render stay transparent and the underlying 2-D content shows through —
//! the same property hardware MSAA's automatic resolve would clobber if
//! aimed straight at the surface / layer view.
//!
//! # Minimal downstream usage
//!
//! ```ignore
//! use agg_gui_demo_wgpu::{ssaa_linear_scale, SsaaFramebuffer};
//!
//! // UI knob: 1 = off, 4 / 9 / 16 = 2× / 3× / 4× linear supersampling.
//! let samples = 9u32;
//! let scale = ssaa_linear_scale(samples);
//!
//! // One-time alloc (logical size × scale).
//! let mut fb = SsaaFramebuffer::new(
//!     device,
//!     widget_w * scale,
//!     widget_h * scale,
//!     surface_format,
//!     /* with_depth = */ true,
//! );
//!
//! // Each frame:
//! fb.ensure_size(device, widget_w * scale, widget_h * scale);
//! // ... begin_render_pass with fb.render_view() + fb.depth_view(), draw your 3-D scene ...
//! fb.blit_to(device, queue, encoder, target_view, target_size, dst_rect, parent_clip, pipelines);
//! ```
//!
//! # Releasing GPU memory
//!
//! In the browser a dropped texture or buffer is freed only when the garbage
//! collector gets to it (see `texture_life`), so what the framebuffer makes
//! is destroyed explicitly. Replaced attachments are destroyed by the next
//! [`SsaaFramebuffer::ensure_size`], and dropping the framebuffer (between
//! frames) destroys the rest.
//!
//! A blit binds bind groups the framebuffer keeps (`ssaa_blit_binds.rs`):
//! one over its colour target, remade when a resize replaces it, and one
//! over a buffer of uniform slots, a slot per blit (two blits recorded into
//! one encoder must not share a slot, or both would see the last write; see
//! [Blits recorded into one encoder](#blits-recorded-into-one-encoder) for
//! the bound on blits per submission). A steady frame makes no bind groups:
//! in Firefox each one lives until the garbage collector runs, from a fixed
//! descriptor heap.
//! [`SsaaFramebuffer::bind_group_counts`] counts what it made.
//!
//! # Blits recorded into one encoder
//!
//! Any number of blits of one framebuffer may be recorded into one encoder,
//! with [`SsaaFramebuffer::ensure_size`] between them or not, and each keeps
//! its own uniforms as long as one submission holds fewer than 256 blits of
//! that framebuffer: the blits take the framebuffer's 256 uniform slots in
//! turn ([`SsaaFramebuffer::blit_downsample_in`] starts again at the first
//! slot in each submission of its context). Past 256 blits in one
//! submission, two of them would draw with the same uniforms.
//!
//! A blit's vertex buffer is made for that one draw. It and the uniform
//! slots are filled through the queue ([`crate::create_buffer_filled`],
//! `queue.write_buffer`), never through a mapping at creation, so a blit on
//! a lost device records nothing harmful instead of panicking; that is why
//! every blit takes the queue. The write lands before the next submission's
//! commands, so the blit recorded into that submission reads the bytes.
//! Only whoever submits the encoder knows when the vertex buffer (or a
//! uniform buffer a frame's blits outgrew) may be destroyed (destroying one
//! before that submit fails it), so the framebuffer does not keep them:
//! [`SsaaFramebuffer::blit_downsample_in`] hands them to a custom render
//! pass's context, which destroys them after the frame's submit, and
//! [`SsaaFramebuffer::blit_downsample_retiring`] hands them to a caller that
//! submits its own encoder. The other blit methods drop them, leaving them
//! to the garbage collector in the browser.

use crate::custom_render::WgpuCustomRenderCtx;
use crate::pipelines::{TexUniforms, WgpuPipelines};
use crate::ssaa_blit_binds::BlitBinds;
use crate::texture_life::{TextureCounts, TextureLedger};
use agg_gui::geometry::Rect;

/// Map a UI-facing "samples" choice to the linear render-target scale factor
/// used when supersampling onto an oversized framebuffer.
///
/// Cell values are pixel multipliers (`1` / `4` / `9` / `16`); the linear
/// scale is `sqrt(samples)`, so a 16-sample request allocates a 4× linear
/// (= 16× pixel) backbuffer that gets bilinear-downsampled to the on-screen
/// rect.
///
/// Saved values from the old MSAA-semantics era (`0` for off) are coerced to
/// `1`.  Anything between supported steps rounds to the nearest supported
/// step so out-of-band saves don't fail loudly.
pub fn ssaa_linear_scale(requested_samples: u32) -> u32 {
    match requested_samples {
        0 | 1 => 1,
        2..=5 => 2,
        6..=12 => 3,
        _ => 4,
    }
}

/// Off-screen single-sample framebuffer for widgets that drive their own GPU
/// pipeline and composite the result onto the shared 2-D render target.
///
/// SSAA happens via *size*: the caller allocates this at `scale × {w, h}`
/// and bilinear-downsamples through [`Self::blit_to`].  This type holds no
/// concept of "samples" — it's just an offscreen colour (+ optional depth)
/// with a composite helper.
///
/// Allocated lazily; call [`Self::ensure_size`] each frame to keep the
/// attachments sized to the current widget rect × scale.
pub struct SsaaFramebuffer {
    /// Single-sample texture used as the render target and as the source of
    /// [`Self::blit_to`].
    color: (wgpu::Texture, wgpu::TextureView),
    /// Optional depth attachment, `sample_count = 1`.
    depth: Option<(wgpu::Texture, wgpu::TextureView)>,
    format: wgpu::TextureFormat,
    with_depth: bool,
    width: u32,
    height: u32,
    /// Linear sampler used by `blit_to`.  Linear minification is the
    /// downsample filter at < 4× linear; at exactly 4× linear (SSAA 16×)
    /// use [`Self::blit_downsample_4x_to`] instead — a single bilinear tap
    /// reads only 4 of the 16 source texels, losing half the AA benefit.
    blit_sampler: wgpu::Sampler,
    /// Attachments this framebuffer made and let go (see `texture_life`):
    /// a resize retires the old pair, the next [`Self::ensure_size`]
    /// destroys it.
    textures: TextureLedger,
    /// The blit's bind groups and uniform slots (`ssaa_blit_binds.rs`). In a
    /// `Mutex` because the blits take `&self`; nothing contends for it.
    blit_binds: std::sync::Mutex<BlitBinds>,
}

impl Drop for SsaaFramebuffer {
    /// A framebuffer is dropped between frames, with its widget (the frame
    /// that last drew it submitted), so its attachments are destroyed now
    /// rather than whenever the browser's garbage collector gets to them.
    fn drop(&mut self) {
        self.textures.retire(&self.color.0);
        if let Some((depth, _)) = &self.depth {
            self.textures.retire(depth);
        }
        let binds = self.blit_binds.get_mut();
        if let Some(buffer) = binds.unwrap_or_else(|e| e.into_inner()).take_buffer() {
            self.textures.retire_buffer(buffer);
        }
        // `textures` destroys what it holds when it drops, after this.
    }
}

impl SsaaFramebuffer {
    /// Build a fresh framebuffer at `(w, h)` with surface `format`.
    /// `with_depth = true` allocates a matching depth buffer; widgets that
    /// only need colour can pass `false`.
    ///
    /// `(w, h)` is the **physical** size of the texture, already multiplied
    /// by the desired linear SSAA scale.  Use [`ssaa_linear_scale`] to map
    /// a samples-style UI value to that multiplier.
    pub fn new(
        device: &wgpu::Device,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
        with_depth: bool,
    ) -> Self {
        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ssaa_blit"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let mut textures = TextureLedger::default();
        let mut fb = Self {
            color: alloc_color(&mut textures, device, w.max(1), h.max(1), format),
            depth: None,
            format,
            with_depth,
            width: w.max(1),
            height: h.max(1),
            blit_sampler,
            textures,
            blit_binds: Default::default(),
        };
        if with_depth {
            fb.depth = Some(alloc_depth(&mut fb.textures, device, fb.width, fb.height));
        }
        fb
    }

    /// Reallocate the attachments if `(w, h)` has changed since the last call.
    /// Cheap when the size is stable.
    ///
    /// Call it once a frame, before recording anything into the
    /// framebuffer. Replaced attachments are destroyed explicitly (in the
    /// browser a dropped texture's video memory is freed only by the garbage
    /// collector), but not at once: the frame's encoder may not be submitted
    /// yet. They are destroyed by the next call, by when the frame that last
    /// drew them has been submitted.
    pub fn ensure_size(&mut self, device: &wgpu::Device, w: u32, h: u32) {
        self.textures.destroy_retired();
        let w = w.max(1);
        let h = h.max(1);
        if (w, h) == (self.width, self.height) {
            return;
        }
        let binds = self.blit_binds.get_mut();
        binds.unwrap_or_else(|e| e.into_inner()).color_replaced();
        self.width = w;
        self.height = h;
        let color = alloc_color(&mut self.textures, device, w, h, self.format);
        let old = std::mem::replace(&mut self.color, color);
        self.textures.retire(&old.0);
        if self.with_depth {
            let depth = alloc_depth(&mut self.textures, device, w, h);
            if let Some((old, _)) = self.depth.replace(depth) {
                self.textures.retire(&old);
            }
        }
    }

    /// How many attachments this framebuffer has made, let go and
    /// destroyed: it holds one colour target (and one depth target when
    /// made with depth) whatever its resize history.
    pub fn texture_counts(&self) -> TextureCounts {
        self.textures.counts()
    }

    /// How many bind groups this framebuffer's blits have made and how many
    /// it keeps: after the first frame, none are made unless a resize
    /// replaces the colour target or a frame blits more often than before.
    pub fn bind_group_counts(&self) -> crate::BindGroupCounts {
        self.binds().counts()
    }

    fn binds(&self) -> std::sync::MutexGuard<'_, BlitBinds> {
        self.blit_binds.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// View to use as the **colour attachment** of the widget's render pass.
    pub fn render_view(&self) -> &wgpu::TextureView {
        &self.color.1
    }

    /// Same view, exposed under the historic name used by post-render
    /// sampling sites (e.g. the screenshot path).
    pub fn resolve_view(&self) -> &wgpu::TextureView {
        &self.color.1
    }

    /// Colour texture handle.  Exposed so a platform shell (currently
    /// `demo-wasm`) can use this `SsaaFramebuffer` as the intermediate
    /// "scene" target — pass `resolve_texture().clone()` to
    /// [`crate::WgpuGfxCtx::set_surface_texture`] so the GPU-direct
    /// screenshot path copies from this scene texture instead of from the
    /// real swap-chain surface (which on WebGL2 cannot advertise
    /// `COPY_SRC` and so can't be the source of a `copy_texture_to_*`).
    pub fn resolve_texture(&self) -> &wgpu::Texture {
        &self.color.0
    }

    /// Depth attachment view, when one was requested at construction.
    pub fn depth_view(&self) -> Option<&wgpu::TextureView> {
        self.depth.as_ref().map(|(_, v)| v)
    }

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

fn alloc_color(
    textures: &mut TextureLedger,
    device: &wgpu::Device,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = textures.create(
        device,
        &wgpu::TextureDescriptor {
            label: Some("ssaa_color"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            // `COPY_SRC` so this texture can serve as the source of a
            // `copy_texture_to_texture` / `copy_texture_to_buffer` —
            // specifically when `demo-wasm` uses an `SsaaFramebuffer` as the
            // intermediate scene buffer behind the screenshot path.  Cost is
            // a flag bit; backends that don't physically support COPY_SRC on
            // a non-swap-chain texture are extinct in practice (wgpu's
            // WebGL2 backend does support it on regular textures).
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn alloc_depth(
    textures: &mut TextureLedger,
    device: &wgpu::Device,
    w: u32,
    h: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = textures.create(
        device,
        &wgpu::TextureDescriptor {
            label: Some("ssaa_depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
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

    #[test]
    fn ssaa_linear_scale_matches_segments() {
        assert_eq!(ssaa_linear_scale(0), 1);
        assert_eq!(ssaa_linear_scale(1), 1);
        assert_eq!(ssaa_linear_scale(4), 2);
        assert_eq!(ssaa_linear_scale(9), 3);
        assert_eq!(ssaa_linear_scale(16), 4);
        // Out-of-band rounds to nearest supported step.
        assert_eq!(ssaa_linear_scale(7), 3);
        assert_eq!(ssaa_linear_scale(100), 4);
    }
}
