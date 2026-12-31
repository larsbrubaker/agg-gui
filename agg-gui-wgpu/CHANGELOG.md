# Changelog

All notable changes to this crate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [Unreleased]

### Added

- Pictures (`draw_image_rgba`, `draw_image_rgba_arc`, `draw_image_rgba_corners` and the rest) drawn
  under `CompOp::Plus` add their light to what is behind them, for fire and glows. They ignored the
  blend mode.

## [0.13.0] - 2026-12-30

### Breaking

- `WgpuPipelines::solid_pipeline` and `WgpuPipelines::solid_bgl` are gone: only turned text used them,
  and it is drawn by the pipeline of shapes now.

### Changed

- Requires agg-gui 0.11.

### Fixed

- Text drawn through a rotation or a shear has smoothed edges. They were steps.
- Curves are divided for the transform they are drawn through, as in agg-gui's software renderers.
  On a 2x screen they had half the points they should, and round shapes drawn through a scale showed
  corners.

## [0.12.0] - 2026-12-26

### Changed

- Requires agg-gui 0.10.

## [0.11.1] - 2026-12-23

### Added

- `wait_for_gpu(device, budget)` waits for everything submitted so far, for a custom render pass
  or an app that waits for its own work: at most `budget` (`GPU_WAIT_BUDGET` is what the crate's
  own waits use), with a hung or lost GPU answered as a `GpuWaitError` where `Device::poll` can
  block for good or panic.
- Solid `DrawCtx::fill_disjoint_circles` batches reuse one antialiased mesh
  for all centers. Gradient fills use the compound path.

## [0.11.0] - 2026-12-12

### Added

- `WgpuGfxCtx` implements agg-gui's `DrawCtx::fill_text_with` and `DrawCtx::measure_text_with`:
  text is shaped under the given `TextShapeHints` on the coverage-mask and the outline paths
  alike.

### Changed

- **Breaking:** agg-gui-wgpu requires agg-gui 0.9.0 (it required 0.8.0), the release that adds
  `fill_text_with` and `TextShapeHints`, and whose `TextAreaScrollInfo::source_line_rows` became
  the query methods `first_row_of_line` / `line_count`. An app moves to agg-gui 0.9.0 with it;
  agg-gui's 0.9.0 entry has the migration.

## [0.10.1]

### Fixed

- An app on Vulkan no longer panics (`Trying to destroy a SwapchainAcquireSemaphore that is still
  in use by a SurfaceTexture`) when a window's `Gpu` is dropped after its device was lost in the
  middle of a frame (after the frame was acquired, before it was presented; an out-of-memory on
  submit loses the device there), and no longer aborts when the `Gpu` is dropped while a panic
  raised in the middle of a frame unwinds. The `Gpu` now destroys the frame it last handed out
  before it releases its surface, as wgpu 31 does itself.

### Added

- `Gpu::release_for_rebuild`: releases a lost device's `Gpu` so that a new one can be made for the
  same window. On DX12 it first lets the dead device finish with the window's swap chain buffers;
  without that, Windows refuses the new device a swap chain for the window, and `Gpu::new` fails
  with `GpuInitError::ConfigureSurface`. Device-loss recovery should call it instead of dropping
  the old `Gpu`.
- `DeviceLostFlag::simulate_loss`, for tests of device-loss recovery: it loses the device the way
  a driver does, invalid at once with its flag raised at once. `Device::destroy` alone raises the
  flag only at the next poll, and that poll also releases the device's resources, which hides what
  a loss in the middle of a frame leaves behind.

## [0.10.0]

### Changed

- **Breaking:** agg-gui-wgpu requires agg-gui 0.8.0 (it required 0.7.0), whose on-screen keyboard
  has a suggestion strip and whose `TextInputHints` has a new `autocorrect` field. An app moves to
  agg-gui 0.8.0 with it.

## [0.9.1]

### Fixed

- A supersampled layer (`SsaaFramebuffer`) whose rect overhangs the window no longer blanks the
  frame: its blit's scissor is cut to the target, where wgpu refused a scissor past its edge (a
  full-window layer at a fractional device pixel ratio was one pixel over, on phones).

## [0.9.0]

### Changed

- **Breaking:** agg-gui-wgpu requires agg-gui 0.7.0 (it required 0.6.0), whose on-screen keyboard
  rises only after a finger's or a pen's press. An app moves to agg-gui 0.7.0 with it.

## [0.8.0]

### Changed

- **Breaking:** agg-gui-wgpu requires agg-gui 0.6.0 (it required 0.5.21) and builds on agg-rust
  2.0.0 (it required 1.1.0), as agg-gui 0.6.0 does. An app moves to agg-gui 0.6.0 with it, and to
  agg-rust 2.0.0 if it depends on agg-rust itself.

## [0.7.3] - 2026-11-22

The first release on crates.io since 0.7.1: it also carries 0.7.2, which was not published on its
own.

### Added

- `FrameCaptureService` serves `agg_gui::frame_capture` requests for a shell: the asked-for frame
  alone renders into an offscreen target (`target_view`), is copied onto the window's surface
  texel for texel (no blending, so it looks exactly as an ordinary frame would) and
  has each requested region copied out (`finish_frame`, or `read_from` for a host already
  rendering offscreen), and `poll` delivers the pixels on later frames without blocking. Frames
  nobody asked to capture are untouched; a lost device (`poll`, `device_lost`) delivers
  `FrameCaptureError::DeviceLost` instead of waiting. A request the app withdrew is not read,
  and its read in flight is abandoned at the next `poll` (staging buffer destroyed, no callback).

## [0.7.2] - 2026-11-19

### Added

- `DrawCtx::composite_retained_layer_scaled` (agg-gui 0.5.17): a retained layer rastered at one
  scale is composited under another by sampling its texture into the quad its content now covers,
  from the same place, rather than being refused as `composite_retained_layer` refuses a layer of
  another size or sub-pixel phase. A layer with a rounded clip is not stretched. Each retained
  layer remembers the scale it was rastered at for this.

## [0.7.1] - 2026-11-17

### Fixed

- In Firefox, an app no longer loses its WebGPU device after a minute or two
  of redraws. Firefox frees a bind group only when JavaScript's garbage
  collector collects it, and takes each one's descriptors from a fixed
  per-device heap (about a million on D3D12), so a UI that made a few
  hundred bind groups every frame (one per draw for its uniforms, one per
  textured draw) ran the heap out while it animated, and the device was
  lost with `Out of memory`. Steady frames now make bind groups only for
  textures made for that frame: the uniform bind groups are made once per
  chunk of the frame's uniform buffer and each draw binds its uniforms at a
  dynamic offset, and the bind groups over textures that outlive a frame
  (images, LCD text, layers) are kept while frames draw them and let go
  when a frame does not or the texture is let go. An `SsaaFramebuffer` (the
  tumble cube, a shell's offscreen scene) keeps its blit's bind groups too:
  one over its colour target, remade when a resize replaces it, and one
  over a buffer of uniform slots, a slot per blit. Only a texture made for
  one frame (a gradient's ramp, a blend-mode composite's copy, an LCD mask
  drawn from a slice) gets a bind group of its own each frame. Pictures are
  unchanged.

### Added

- `WgpuGfxCtx::bind_group_counts()` returns `BindGroupCounts`: how many bind
  groups the context has made, by kind (`uniform`, `texture`, `one_frame`),
  and how many it keeps (`cached`). After the first frames of a steady UI
  only `one_frame` grows. `SsaaFramebuffer::bind_group_counts()` counts a
  framebuffer's blit bind groups the same way.

### Changed

- The uniform bind-group layouts of `WgpuPipelines` (`solid_bgl`,
  `aa_solid_bgl`, `aa_texture_bgl0`, `gradient_bgl0`, `tex_bgl0`,
  `layer_bgl0`, `lcd_bgl0`, `lcb_bgl0`) take a dynamic offset. Code that
  makes its own bind group against one of them passes the offset of its
  uniforms in `set_bind_group` (`&[0]` for a buffer of its own) instead of
  `&[]`.
- An `SsaaFramebuffer` blit hands one per-draw buffer (its quad) to
  `retire` instead of two: its uniforms are in slots the framebuffer keeps
  (64 KiB at most). A `blit_downsample_in` blit starts at the first slot in
  each submission of its context and grows the slots when a submission
  blits more often than any before, handing the outgrown uniform buffer to
  `retire` once; destroy what `retire` receives after the submit, as before.
  The other blits (`blit_to`, `blit_downsample_to`, the 3x / 4x variants,
  `blit_downsample_retiring`) take 256 slots in turn, so any number of them
  may be recorded into one encoder, `ensure_size` between them or not, as
  long as one submission holds fewer than 256 blits of one framebuffer.

## [0.7.0] - Not published on its own; first on crates.io in 0.7.1

### Fixed

- A frame drawn on a lost graphics device no longer panics the app. Every
  buffer made on a lost device is invalid, and a buffer filled through a
  mapping at creation (`wgpu::util::DeviceExt::create_buffer_init`) panicked
  in `Buffer::get_mapped_range` on the first frame after the loss, before the
  shell could see `Gpu::device_lost` and rebuild (the SSAA blit's
  `ssaa_blit_uniforms`, reached every frame the tumble cube draws). The SSAA
  blits, the blend-mode proxy blit and the tumble cube now fill their buffers
  through the queue: on a lost device the write is an error the device's
  error handler gets (`UncapturedErrors` counts it), the frame is lost, and the
  shell rebuilds and redraws. Pictures are unchanged.
- Reading back a mapped buffer of a lost device no longer panics. A loss
  destroys every buffer made on the device, a read-back mapped before the
  loss included, and `Buffer::get_mapped_range` on a destroyed buffer panics;
  every read-back now checks the device's loss record right before its read:
  - `HeadlessTarget::read_rgba` / `read_framebuffer` (and `HeadlessFrame`'s)
    return `HeadlessError::DeviceLost`.
  - `WgpuGfxCtx::read_screenshot` and `DrawCtx::read_captured_screenshot`
    return an empty buffer.
  - `WgpuGfxCtx::poll_capture_readback` and `poll_capture_readback_scaled`
    return `None` and drop the read-back in flight (its map may have
    completed frames before the loss), without polling the lost device,
    which wgpu panics on.

  The wait before a read-back reports the loss it finds itself: after
  `Device::destroy` the poll that finds the queue empty frees the device's
  buffers, runs the lost callback and still succeeds, and that wait now
  returns the loss instead of letting its read go ahead.

  The record is the context's `DeviceLostFlag` (below): a context made with
  `WgpuGfxCtx::new` and never given one reads back as before.

### Added

- `create_buffer_filled(device, queue, &BufferInitDescriptor)`: a buffer
  holding the given bytes, filled by `queue.write_buffer`, the same size and
  bytes `create_buffer_init` gives. A custom render pass uses it for any
  buffer it fills on the frame path, so its frame survives a lost device too.
  `MAP_READ` / `MAP_WRITE` usages are not supported.
- `DeviceLostFlag`: a clonable handle on a device's loss record, with
  `is_lost()` and `lost_reason()`. On one thread that polls the device it is
  raised no later than the poll that destroys the device's buffers; a poll on
  another thread between a check and a read is the one case it cannot cover.
  Never raised in the browser, where nothing records a loss and WebGPU does
  not destroy mapped ranges. `Gpu::device_lost_flag()` and
  `HeadlessGpu::device_lost_flag()` return the device's; `Gpu::device_lost()`
  reads the same record. `DeviceLostFlag::watch(&device)` (native only)
  makes the flag for a device the app opened itself, such as a compute
  device of its own; it replaces that device's lost callback, so a callback
  set before stops being called and the device is watched once.
- `WgpuGfxCtx::set_device_lost(&flag)`, `with_device_lost(&flag)` and
  `device_lost()`: the context's flag, which its read-backs check. agg-gui-shell
  and `HeadlessFrame` hand the device's over. Migration: a host that makes its
  own `WgpuGfxCtx` from a `Gpu` adds
  `.with_device_lost(gpu.device_lost_flag())`; without it the context's flag is
  never raised and its read-backs are unguarded.
- `WgpuCustomRenderCtx::device_lost: &DeviceLostFlag`, the context's flag. A
  custom pass that reads a mapped buffer of its own checks
  `ctx.device_lost.is_lost()` right before `get_mapped_range`, and one that
  reads later (a later frame, a worker) keeps `ctx.device_lost.clone()` and
  checks it then, after that thread's last poll. The struct is
  `#[non_exhaustive]`, so the new field is not breaking.

### Changed

- **Breaking:** the `SsaaFramebuffer` blits take the queue they fill their
  per-draw buffers with, right after the device: `blit_to`,
  `blit_downsample_3x_to`, `blit_downsample_4x_to`, `blit_downsample_to` and
  `blit_downsample_retiring` each gain `queue: &wgpu::Queue` as their second
  parameter. Migration: pass the queue the encoder is submitted on
  (`WgpuCustomRenderCtx::queue` inside a custom render pass).
  `blit_downsample_in` is unchanged.

## [0.6.1] - 2026-11-09

### Changed

- Every device this crate creates (`Gpu::new`'s and `HeadlessGpu`'s) gets the
  adapter's own `max_storage_buffer_binding_size` and `max_buffer_size`
  instead of wgpu's defaults (128 MiB and 256 MiB), so a custom render pass
  can bind and read back buffers as large as the card allows (a compute pass
  over a view of many millions of pixels). The request equals what the
  adapter reports, so it cannot fail device creation; every other limit is
  unchanged. A buffer above the old 256 MiB limit (or a storage binding above
  128 MiB) now reaches the driver instead of failing wgpu's validation, so a
  consumer that relied on that validation error to catch an oversized buffer
  checks the size against `device.limits()` itself.
- Those devices also get `wgpu::Features::TIMESTAMP_QUERY` whenever the
  adapter offers it (never when it does not, so it cannot fail device
  creation), whatever `GpuConfig::optional_features` /
  `HeadlessOptions::optional_features` hold, so a custom render pass can time
  its own work on the GPU's clock: `device.features()` now includes
  `TIMESTAMP_QUERY` wherever the adapter offers it.

## [0.6.0] - 2026-10-29

### Added

- `WgpuCustomRenderCtx::retire_buffer`: a custom render pass hands over a
  buffer made for this frame only, and the context destroys it right after
  the frame's submit (the earliest safe moment; dropping it frees nothing in
  the browser until the garbage collector runs).
- `SsaaFramebuffer::blit_downsample_in(&mut ctx, factor)`: the downsample
  blit from inside a custom render pass, onto its target at its
  `screen_rect` and clip, with the blit's buffers handed to the context.
  Safe however many times one framebuffer is drawn in a frame.
- `SsaaFramebuffer::blit_downsample_retiring(..., factor, retire)`: the
  downsample blit for a caller that submits its own encoder; the blit's two
  per-draw buffers go to `retire`, to be destroyed after that submit.
- `BufferCounts` and `WgpuGfxCtx::buffer_counts`: how many single-frame
  buffers the context has been given to destroy (its blend-mode proxy blit's
  uniforms, buffers custom render passes retire) and has destroyed;
  `waiting()` is 0 after every frame's submit.

- Device generations: `next_device_generation()` hands out a process-wide,
  increasing `u64` that no two devices share. `Gpu::device_generation` and
  `HeadlessGpu::device_generation` report the one taken when the device was
  made (a device-loss rebuild's new `Gpu` gets a new one);
  `WgpuGfxCtx::set_device_generation` / `with_device_generation` record it on
  the context (a context with none records a fresh one of its own), and
  `WgpuGfxCtx::device_generation`, `HeadlessFrame::device_generation` and
  `WgpuCustomRenderCtx::device_generation` report it. A custom renderer keys
  its GPU state on it instead of `wgpu::Device` equality, which compares an id
  unique only within one `wgpu::Instance` (every agg-gui device has its own),
  so a rebuilt device could compare equal to the lost one.
- Frame completion times: each window frame's `end_frame` registers
  `queue.on_submitted_work_done` right after its submit and records the time
  until wgpu reports the frame done, without waiting.
  `WgpuCustomRenderCtx::frame` (and `WgpuGfxCtx::frame_number`) is the number
  of the frame being recorded; `WgpuCustomRenderCtx::last_frame_completion`
  (and `WgpuGfxCtx::last_frame_completion`) is the latest finished frame as a
  `FrameCompletion { frame, submit_to_done_ms }`: whole-window GPU time plus
  queue latency, an upper bound where wgpu reports finished work only at the
  next submit or poll (native, WebGL2). For a frame cost on GPUs without
  timestamp queries.
- `WgpuCustomRenderCtx::lost_frames`: how many frames the device has lost to
  GPU work wgpu rejected (validation errors from any pass, out-of-memory), so
  a custom render pass that keeps its finished picture between frames knows
  when a frame it recorded into never reached its texture. The count comes
  from the `UncapturedErrors` recorded with `WgpuGfxCtx::set_uncaptured_errors`
  / `with_uncaptured_errors` (also read by `WgpuGfxCtx::lost_frames`); the
  native and web shells record theirs. `UncapturedErrors` now builds for
  wasm32, and `UncapturedErrors::install_reporting` reports each error through
  the caller's own function.
- `WgpuGfxCtx::set_adapter` / `with_adapter` (and `adapter()`,
  `downlevel_capabilities()`): record the adapter the device came from.
  `WgpuCustomRenderCtx::adapter` and `WgpuCustomRenderCtx::downlevel` hand it
  and its `DownlevelCapabilities` to every custom render pass, so a 3-D view
  chooses its passes (independent blend, which WebGL2 lacks) without probing
  the device. `HeadlessFrame` records its adapter.
- `WgpuGfxCtx::texture_counts` / `SsaaFramebuffer::texture_counts` (a
  `TextureCounts` of textures made, waiting and destroyed) and
  `WgpuGfxCtx::retire_texture`, which destroys a caller's texture after the
  next frame's submit.
- `WgpuGfxCtx::begin_overlay_frame`: start a frame that paints over the
  target's current pixels (no clear is queued, and `reset` adds none), for a
  pass drawn on top of a finished frame before it is presented.
- `GpuMemoryHints` and `GpuConfig::with_memory_hints`: how a device's
  allocator reserves memory. Windows keep `Performance` by default.
- `HeadlessOptions` (`force_fallback_adapter`, `startup_budget`,
  `memory_hints`), `HeadlessGpu::shared_with_options`,
  `HeadlessGpu::create_with_options`, `HeadlessGpu::memory_hints`, and
  `HeadlessError::CreationPanicked`.
- Bounded GPU waits: `HeadlessFrame::try_render` / `try_render_app` return the
  outcome of the frame-pacing wait, `HeadlessError::GpuTimeout` and
  `HeadlessError::DeviceLost` (with wgpu's reason) report a hung or lost GPU,
  `HeadlessGpu::device_lost_reason` says why a device was lost, and
  `HeadlessTarget::with_wait_budget` / `HeadlessFrame::set_wait_budget` set the
  bound (`GPU_WAIT_BUDGET`, 30 s, by default).

### Changed

- `SsaaFramebuffer::blit_to`, `blit_downsample_3x_to`, `blit_downsample_4x_to`
  and `blit_downsample_to` behave as before: their per-draw buffers are
  dropped after recording, so in the browser they are freed only by the
  garbage collector. A caller blitting every frame moves to
  `blit_downsample_in` (inside a custom render pass) or
  `blit_downsample_retiring` (with its own encoder) to have them destroyed.
  `ensure_size` destroys only replaced attachments, so calling it more than
  once a frame is safe.

- Every texture the context replaces or lets go (evicted image and text
  textures, retained layers rebuilt at a new size, screenshot targets,
  per-frame gradient ramps and blend-mode copies, a resized `SsaaFramebuffer`'s
  attachments, a resized `HeadlessFrame`'s target) is destroyed explicitly
  after the submit that last used it, instead of waiting for the browser's
  garbage collector, so a canvas resized every frame no longer runs a phone
  out of GPU memory. Transient layers are pooled by size and reused frame to
  frame, so steady frames make no layer textures.
- Headless frame pacing, headless read-back, `WgpuGfxCtx::read_screenshot` and
  the blocking capture read-back wait at most their budget for the GPU instead
  of forever, so a GPU that hangs or loses its device fails the call (a
  logged warning from `HeadlessFrame::render`, an error from the rest) rather
  than parking the thread.

- **Breaking for consumers that set `default-features = false`:** wgpu's WebGL2 backend is the
  new `webgl` feature (on by default; it only affects wasm32), so such a consumer that renders
  through WebGL2 must now enable `webgl` (or enable wgpu's `webgl` itself). A WebGPU-only browser
  app leaves it off, which keeps wgpu's GLES backend, its GLSL shader writer and glow out of the
  wasm (about 2.4 MB of code).
- The headless device opens with `GpuMemoryHints::MemoryUsage` by default:
  on Vulkan (GTX 1070) the device alone reserved 198 MiB with `Performance`
  and 18 MiB with `MemoryUsage`, paid by every process of a per-test runner.
- A shared headless device that times out is no longer a failure for the rest
  of the process: each call waits until its own budget after the creation
  began, the request keeps running, and once it returns every later call
  gets the device. A hung request still times out every call, and a call past
  the deadline is told at once. A loaded machine (parallel builds) needed more
  than the 15 s default for an ordinary device request, which then failed
  every GPU test in the binary.
- A panic inside the shared headless device request is cached as
  `HeadlessError::CreationPanicked` for every caller, instead of unwinding
  into the first caller and being retried by the next call: the shared device
  gives every caller the same answer.

- `HeadlessFrame::render` (and `render_app`) keeps at most two frames on the
  GPU, as a window's double-buffered swap chain does: once a frame is
  submitted it waits until the frame before it has finished, and it returns
  the `wgpu::SubmissionIndex` that ends the frame. Unpaced, a headless harness
  ran as far ahead of the GPU as the backend allowed (Metal: 4096 outstanding
  command buffers), and several test processes sharing the GPU spent most of
  their time blocked in the driver (MatterCAD's headless UI tests: about 90%
  of the time in `-[MTLCommandQueue commandBuffer]`).

### Fixed

- The wgpu tumble cube (`WgpuTumbleCubeRenderer`) draws again after the shell
  rebuilds a lost device: its GPU state and supersampled framebuffer are keyed
  on `WgpuCustomRenderCtx::device_generation` (and the surface format) and
  built again on a new device, instead of recording the lost device's buffers
  and textures into the new device's frames, a validation error that threw
  every later frame away. A new surface format now rebuilds the framebuffer
  too, not only the pipeline.
- Buffers agg-gui-wgpu makes and lets go are destroyed explicitly after the
  submit that last used them, as its textures already were, instead of
  waiting for the browser's garbage collector (in the browser dropping a
  `wgpu::Buffer` frees nothing; Firefox ran out of GPU memory while the tumble
  cube drew). Covered: the tumble cube's SSAA blit buffers (handed to the
  context, destroyed after the frame's submit, so a cube drawn twice in one
  frame stays valid), the blend-mode proxy blit's uniforms (after the
  frame's submit), buffer-arena
  chunks replaced by larger ones (after the frame's submit) and all chunks
  when the context drops, screenshot and scaled-capture staging and uniform
  buffers (once read or abandoned), and the tumble cube's buffers and face
  textures when its state is replaced or dropped.

- LCD and gray text masks (and LCD backbuffers) larger than the GPU's
  `max_texture_dimension_2d` are drawn in tiles instead of failing validation:
  a single line a few thousand characters long no longer panics on wgpu's
  default error handler or loses the frame. Text that fits is one tile, as
  before.

- Images larger than the GPU's limit are shrunk to fit before upload and still
  cover their rectangle, drawing blurrier than the source.

- Layers are held to the GPU's limit: content past it is not drawn, instead of
  the layer failing validation.

- A `reset` after `begin_frame` (as the shells' `default_paint` makes) keeps
  the frame's clear instead of dropping it with the queued commands, so a
  window frame starts from the theme's background rather than the surface's
  old contents (transparent black in a browser, earlier frames' drawing under
  anything animated). `DrawCtx::clear` before anything is drawn replaces the
  frame's clear, so a paint that starts by clearing still gets its colour.
- The `lcb_flatten` pass (a two-plane LCD backbuffer blitted inside a transparent layer) emits the
  ink's own straight colour at the weighted alpha instead of the per-channel premultiplied colour
  plane, so non-black text collapses to one colour: a 0.2-gray label showed a channel spread of 29
  inside the layer, black showed none.

### Added

- `choose_surface_format`, the swap-chain format rule both shells share
  (agg-sharp `WebGpuRenderDevice.PickSurfaceFormat`): Bgra8Unorm whenever it
  is offered, else the first non-sRGB format, else the surface's first
  preference. `Gpu::new` now uses it, so a surface listing `Rgba8Unorm` before
  `Bgra8Unorm` configures `Bgra8Unorm` (the headless frame's format) where it
  used to take `Rgba8Unorm`.
- `UncapturedErrors` (native): a device's uncaptured-error handler that logs
  and counts wgpu errors instead of wgpu's default panic. `Gpu::new` installs
  it on the window's device (`Gpu::uncaptured_errors`), so a submission wgpu
  rejects — a custom renderer recording an invalid copy, say — costs that
  frame and the next frame starts whole, where it used to panic the app
  (agg-sharp `PresentFailureContainmentTests`). `HeadlessGpu` keeps wgpu's
  panicking default so tests fail loudly.

- Software rendering on request (native only), agg-sharp's
  `UseSoftwareAdapter`: `GpuConfig::force_fallback_adapter` /
  `with_force_fallback_adapter` makes `Gpu::new` demand wgpu's fallback
  adapter (WARP on Windows, lavapipe/llvmpipe on Linux; macOS has none) and
  run the same shaders on it, inside the same start-up budget. With no
  fallback adapter it returns `GpuInitError::NoFallbackAdapter`, whose text is
  written for the user. `HeadlessGpu::shared_with(force_fallback_adapter)`
  takes the same option (`HeadlessError::NoFallbackAdapter` when the platform
  has none). `Gpu::adapter` and `HeadlessGpu::adapter` report the adapter
  chosen as an `AdapterSummary` (name, backend, `is_fallback`), and
  `Gpu::adapter_info` gives wgpu's full `AdapterInfo`; `Gpu::new` logs it at
  `info`.

- `headless` (native only): paint a whole widget tree on the GPU with no
  window and read it back. `HeadlessGpu::shared()` returns one device and
  queue for the process, requested with `Gpu::new`'s backends, features,
  limits and start-up budget, or a `HeadlessError` saying why there is none
  (`NoAdapter` on a machine without a GPU). `HeadlessTarget` is an offscreen
  texture in `HEADLESS_FORMAT` (`Bgra8Unorm`, the shells' frame format) or any
  8-bit RGBA/BGRA format, with `read_rgba` (RGBA8, top row first, no row
  padding) and `read_framebuffer` (an `agg_gui::Framebuffer`, bottom row
  first). `HeadlessFrame` pairs a `WgpuGfxCtx` with a target and runs a
  shell's frame around a paint closure (`render`) or an `App`
  (`render_app`), so blend modes, retained layers and `WgpuCustomRender`
  passes behave as on a window. The crate's own GPU tests now run on this
  device and target.

- `DrawCtx::set_blend_mode` works on the GPU: solid fills, solid strokes and
  grayscale text draw through every SVG compositing operator (`CompOp`) and
  match the software `GfxCtx` pixel for pixel at the same cover (within 2 per
  channel), as agg-sharp's `GpuCompOp` does for `Graphics2DGpu`. Each draw
  renders its cover into a transparent layer, then a composite pass reads a
  copy of the destination and applies `agg_rust::comp_op`'s formulas once per
  pixel; `Dst` draws nothing. Gradient fills, images and LCD text ignore the
  mode, as they do in software. The destination copy needs `COPY_SRC`:
  layers now have it, and when the surface handed over with
  `set_surface_texture` lacks it (or none was handed over), a frame that uses a
  blend mode renders into a readable proxy texture and blits it onto the
  surface. The mode is saved and restored with `save`/`restore` and carries
  into layers.

- `gpu_budget` (agg-sharp `GpuStartup` / `GpuTeardown`):
  `create_within_budget` and `drain_within_budget` run a device build or a GPU
  drain on their own thread within a wall-clock budget, with
  `GPU_STARTUP_BUDGET` (15 s) and `GPU_TEARDOWN_BUDGET` (5 s). `Gpu::new` runs
  its adapter and device requests within `GpuConfig::startup_budget` and
  returns the new `GpuInitError::StartupTimedOut` when it expires;
  `Gpu::release_within_budget` drains before releasing and leaks the device
  rather than wait past the budget. A device already lost, or one whose drain
  fails (wgpu 29 panics when it polls a lost device; the panic is caught), is
  released without waiting. When the OS refuses a thread, the budgeted work
  runs inline.

### Changed

- `clip_path` masks fade over `AA_HALO_WIDTH` (half a pixel, agg-sharp's
  `HaloWidth`) like every GPU fill, instead of a full pixel, so a clip edge
  and a fill edge on the same outline match.
- Vertex, index and uniform data reach the GPU with one `queue.write_buffer`
  per arena chunk per frame instead of one per allocation (about three per
  draw command). wgpu backs every `write_buffer` with a staging buffer it
  creates and destroys, which on Metal cost about half of an idle repaint's
  main-thread time plus a third more in `device.poll`; the arena now stages
  each chunk's bytes on the CPU and uploads them before the frame's submit.

- `Gpu::new` builds its adapter and device on a separate thread and can now
  return `GpuInitError::StartupTimedOut` (new variant) when
  `GpuConfig::startup_budget` (new field) expires. `GpuInitError` and
  `GpuConfig` are `#[non_exhaustive]`, so the new variant and field compile
  against existing code (no exhaustive match or struct literal is possible);
  the behaviour change is that a driver that never answers is now an error
  instead of a hang.

## [0.5.3] - 2026-09-28

### Added

- `DrawCtx::clip_path` on `WgpuGfxCtx`: the clip layer is composited through
  a tessellated mask mesh (new layer-mesh pipeline and masked layer pop).
  Requires agg-gui 0.5.1, which adds the trait method.
- `Gpu::try_acquire_frame() -> Result<FrameAcquire, SurfaceError>`, with
  `FrameAcquire::{Frame, Skip(RetryWake)}` and
  `RetryWake::{Now, After(Duration), OnEvent}`: the caller, which owns the
  event loop, arranges the retry wake. `RetryWake::OnEvent` means *no*
  self-scheduled retry — the window is `Occluded`, or the acquire hit a
  validation error — so a shell must wake itself from a window event (e.g.
  request a redraw on `WindowEvent::Occluded(false)`); this is the old
  "skip without requesting a redraw" behaviour, made explicit.
- `SurfaceError::ConfigureRetriesExhausted` — the swap chain stayed
  unconfigured for longer than the retry budget, over at least 12 failed
  attempts. Carries wgpu's last error text, the span and the attempt count.
- `Gpu::surface_configured()` — read-only: `false` while a configure-failure
  run is in progress, so a shell can hold off attempts that cannot succeed
  (agg-gui-shell uses it to stop painting a minimized window only then).
- `GpuConfig::surface_retry_budget` / `with_surface_retry_budget` (default
  10 s; `Duration::MAX` retries forever).
- `GpuInitError::ConfigureSurface` — the initial configure failed (not
  retried: it creates the swap chain, so failure is a real error).

### Changed

- A failed `Surface::configure` no longer panics the process. Every native
  configure (`Gpu::new`, `Gpu::resize`, the stale-swap-chain reconfigure
  during acquire) runs inside `Validation` and `Internal` error scopes and
  checks for device loss. A failure after start-up is logged (`warn` once
  per run, `debug` on repeats, `info` on recovery) and retried by
  `try_acquire_frame`: first retry immediate, then 50 ms doubling to a 1 s
  cap, no frame acquired from the unconfigured surface meanwhile.
- `Gpu::acquire_frame` is now a compatibility wrapper over
  `try_acquire_frame` (prefer the new method; it will be deprecated in 0.6).
  It schedules `RetryWake::After` through
  `agg_gui::animation::request_draw_after`, and panics with the
  `SurfaceError` once the retry budget is spent — where it previously
  panicked inside wgpu on the first failed configure.

### Fixed

- `draw_image_rgba_corners` sampled images under the mipmap threshold with
  nearest filtering, leaving rotated or scaled sprites jagged; corner quads
  now always sample linearly. The axis-aligned 1:1 arc blit is unchanged.
- DX12 resize crash (`In Surface::configure - Invalid surface` /
  `DXGI_ERROR_INVALID_CALL`, then `E_ACCESSDENIED` on swap-chain
  re-creation): `WgpuGfxCtx` kept a clone of the frame's surface texture for
  read-back and never dropped it, so the back buffer outlived `present()`.
  New `WgpuGfxCtx::present(frame)` releases that stash (and any unconsumed
  `begin_frame` view) and then presents; `release_frame_texture()` is the
  release half for shells that don't present a frame. `set_surface_texture`
  logs one `warn!` per context when it finds a texture still stashed from an
  earlier frame. Shells should present through `WgpuGfxCtx::present` rather
  than `SurfaceTexture::present`. Root cause found by Nick LeFors
  (larsbrubaker/agg-gui#6).

## [0.5.2] - 2026-08-26

### Added

- `GpuConfig::with_optional_features` — device features requested when, and
  only when, the adapter offers them (the set is masked against
  `adapter.features()` before `request_device`, so an absent feature degrades
  instead of failing device creation). Needed by AtomArtist's depth-peel
  renderer, which uses `FLOAT32_BLENDABLE` when present and falls back to
  half-float depth when not; general enough for any renderer with an
  adapter-dependent fast path.

## [0.5.1] - 2026-08-26

### Added

- `Gpu::device_lost()` — wgpu reports device loss (TDR, driver reset, GPU
  removal, RDP session change) out-of-band through a callback, so a shell that
  only inspects `get_current_texture` keeps rendering nothing forever
  afterwards. `Gpu` now installs that callback and latches a flag for the shell
  to poll once per frame; our own `Device::destroy` is not counted as a loss.
  Recovery is to build a fresh `Gpu` for the same window — `agg-gui-shell`
  does this and tells the app to drop its cached GPU resources.
- `pick_present_mode` — the surface-capability fallback used below, exposed
  because it is pure and useful to a shell configuring its own surface.

### Changed

- `Gpu::new` falls back to `PresentMode::Fifo` when the requested explicit
  present mode is not in the surface's capabilities, instead of configuring an
  unsupported mode. The `Auto*` modes pass through untouched — wgpu resolves
  those itself.

## [0.5.0] - 2026-08-26

### Added

- **Initial release.** `agg-gui-wgpu` is the wgpu renderer extracted out of the
  agg-gui repo's in-repo `demo-wgpu` crate so apps can depend on the renderer
  without pulling in demo content or a platform shell. Versioned in lockstep
  with `agg-gui` 0.5. It contains:
  - `WgpuGfxCtx` — the `DrawCtx` implementation, its pipelines and shaders, the
    per-frame buffer arena, texture caches, compositing layers, and LCD
    subpixel text.
  - `custom_render` — the `WgpuCustomRender` hook for widgets that record their
    own render passes into the frame.
  - `ssaa::SsaaFramebuffer` and `ssaa_linear_scale`.
  - Screenshot capture and read-back (full-surface, scaled, and region), plus
    `RectInPixels` and `LastEndFrameStats`.
  - `gpu::Gpu` — the device + surface bundle for a native window, with the
    surface-acquire recovery policy and the max-texture-dimension clamp.
- `WgpuGfxCtx::begin_frame(view)` — the frame's render target is now installed
  through a real method instead of a free function reaching into crate-private
  fields. `WgpuGfxCtx::surface_format()` exposes the configured target format
  so a custom renderer can match it.

### Changed

- The surface-acquire policy is now shared by both native shells rather than
  duplicated. The two copies disagreed about `Timeout`: it now skips the frame
  **and requests another redraw**, so a reactive event loop cannot wedge itself
  waiting for an event that never comes. `Outdated`/`Lost` still reconfigure and
  retry within the same frame, `Occluded`/`Validation` still skip silently.
- Surface configuration is clamped to the device's `max_texture_dimension_2d` on
  every `configure`, not just in the demo shell that had the clamp.
- `Gpu::new` returns a `Result` instead of panicking, and states its
  `COPY_SRC` requirement explicitly (`CopySrc::Never` / `IfSupported` /
  `Required`) rather than assuming the surface supports read-back. A surface
  that reports no formats or no alpha modes yields `GpuInitError::NoSurfaceFormats`
  / `NoAlphaModes` instead of an index panic.
- `GpuConfig`, `CopySrc`, `GpuInitError`, `SurfaceAcquire`, `WgpuPaintContext`
  and `WgpuCustomRenderCtx` are `#[non_exhaustive]` so they can grow without a
  breaking release. Build a `GpuConfig` with `GpuConfig::new(label)` plus
  `with_copy_src` / `with_present_mode` rather than a struct literal.
- The `agg-gui` dependency is taken with `default-features = false`; enable this
  crate's `reflect` feature to forward `agg-gui/reflect`.

### Removed

- `DrawCommand::DrawBarGrid`, the hard-coded variant for the demo's 3-D cube.
  The cube now uses the public `custom_render` hook like any other GPU widget.

### Migrating from `demo-wgpu`

- Depend on `agg-gui-wgpu = "0.5"` in place of the path dependency on
  `demo-wgpu`, and require `agg-gui = "0.5"`. A `[patch.crates-io]` entry for
  `agg-gui` is ignored when the version requirement does not match the
  patched crate, so an old `"0.2"` requirement quietly builds the crates.io
  0.2 release instead of the local checkout.
- `begin_frame(&mut ctx, view)` is `ctx.begin_frame(view)`.
- An app's own copy of the GPU setup becomes
  `Gpu::new(target, (w, h), GpuConfig::new("label"))`. `target` is any
  `impl Into<wgpu::SurfaceTarget<'static>>`: the renderer has no winit
  dependency.
- The `Gpu` fields are accessors: `gpu.device()`, `gpu.surface_format()`,
  `gpu.config().width`.
- An app's own surface-acquire match becomes
  `gpu.acquire_frame(|| window.request_redraw())`.
- Usage flags that always included `COPY_SRC` become
  `GpuConfig::with_copy_src(CopySrc::Never | IfSupported | Required)`; a
  present mode is asked for with `GpuConfig::with_present_mode`, falling back
  to `Fifo` where the surface lacks it; `gpu.device_lost()` reports a lost
  device.
- Matches over `SurfaceAcquire` and `GpuInitError` need a `_ =>` arm
  (`#[non_exhaustive]`).
- The inspector's typed editors need `features = ["reflect"]`.
- The minimum Rust version is 1.88.
- The renderer's inlined drawing code is compiled into the calling crate, so
  a debug build at `opt-level = 0` draws frames about ten times slower. Set
  `opt-level = 1` under `[profile.dev]` and `opt-level = 2` under
  `[profile.dev.package."*"]` in the app's workspace.
