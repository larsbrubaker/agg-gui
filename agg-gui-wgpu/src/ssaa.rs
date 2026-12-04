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
//! This file holds the framebuffer itself (its attachments, their sizing
//! and release); its blits, and the scissor arithmetic they share, are in
//! `ssaa_blit.rs`, a child module so they can reach the private colour
//! target and bind groups.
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

use crate::ssaa_blit_binds::BlitBinds;
use crate::texture_life::{TextureCounts, TextureLedger};

#[path = "ssaa_blit.rs"]
mod blit;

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

#[cfg(test)]
mod tests {
    use super::*;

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
