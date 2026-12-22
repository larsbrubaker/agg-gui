//! One painted frame: surface acquire, the host's frame body, the deferred
//! screenshot read-back, present — and the retry wake for a frame the surface
//! refused ([`schedule_skipped_frame`]).
//!
//! Split out of `run.rs` so the event loop file is about events. The state
//! that only the paint path cares about — the render context, the layout-skip
//! key, the frame counter, the app's frame captures — lives in [`Painter`].
//!
//! A frame an app asked to capture (`agg_gui::frame_capture`) is the one
//! frame rendered offscreen and blitted onto the surface, so its pixels can
//! be read without configuring the surface `COPY_SRC` (which costs Metal its
//! framebuffer-only surfaces); every other frame renders straight into the
//! surface (`agg_gui_wgpu::FrameCaptureService`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use agg_gui::frame_policy::{LayoutKey, LayoutTracker};
use agg_gui::App;
use agg_gui_wgpu::{FrameAcquire, FrameCaptureService, Gpu, RetryWake, WgpuGfxCtx};
use winit::window::Window;

use crate::config::ScreenshotConfig;
use crate::host::{start_frame, Frame, ShellHost};
use crate::screenshot::{should_capture, write_png};
use crate::ShellError;

/// What one call to [`Painter::paint`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct PaintOutcome {
    /// A frame reached the compositor. `false` means the surface would not
    /// hand out a texture (minimized, occluded, lost) — nothing was drawn.
    pub(crate) painted: bool,
    /// The surface cannot make progress until an external event.
    pub(crate) awaiting_event: bool,
    /// A pending deterministic capture fired this frame.
    pub(crate) captured: bool,
    /// The surface refused the frame because a failed configure is backing
    /// off, and the retry is due at this time. The loop waits for it instead
    /// of polling — see `redraw_schedule::next_control_flow`.
    pub(crate) retry_at: Option<Instant>,
}

/// The per-call inputs to [`Painter::paint`], bundled so the signature stays
/// readable.
pub(crate) struct PaintRequest<'a> {
    /// Coalesced window resize to apply before acquiring the surface.
    pub(crate) pending_resize: &'a mut Option<(u32, u32)>,
    pub(crate) input_since_last_frame: bool,
    /// A still-pending deterministic capture, if one is configured.
    pub(crate) capture: Option<&'a ScreenshotConfig>,
}

/// Owns the render context and the per-frame bookkeeping.
pub(crate) struct Painter {
    ctx: WgpuGfxCtx,
    /// The layout key (surface size, device scale, invalidation epoch) of
    /// the last laid-out frame — `agg_gui::frame_policy`, shared with the web
    /// shell and headless drivers. Layout is skipped while it is unchanged.
    layout: LayoutTracker,
    startup: Option<Instant>,
    frames_painted: u64,
    last_duration: Duration,
    /// The app's one-shot frame captures (`agg_gui::frame_capture`).
    capture: FrameCaptureService,
}

impl Painter {
    pub(crate) fn new(gpu: &Gpu, startup: Option<Instant>) -> Self {
        Self {
            ctx: Self::make_ctx(gpu),
            layout: LayoutTracker::new(),
            startup,
            frames_painted: 0,
            last_duration: Duration::ZERO,
            capture: FrameCaptureService::new(),
        }
    }

    fn present(&mut self, frame: wgpu::SurfaceTexture) {
        self.ctx.present(frame);
        // A hidden surface can refuse the initial paint. Time the first actual present.
        if let Some(start) = self.startup.take() {
            eprintln!("[startup] first present: {:.2?}", start.elapsed());
        }
    }

    fn make_ctx(gpu: &Gpu) -> WgpuGfxCtx {
        WgpuGfxCtx::new(
            Arc::clone(gpu.device()),
            Arc::clone(gpu.queue()),
            gpu.surface_format(),
            gpu.config().width as f32,
            gpu.config().height as f32,
        )
        .with_adapter(gpu.wgpu_adapter())
        // Custom render passes see the device's rejected frames as
        // `WgpuCustomRenderCtx::lost_frames`.
        .with_uncaptured_errors(gpu.uncaptured_errors())
        // Screenshot read-backs and custom render passes check the device's
        // loss before reading a mapped buffer, which a loss destroys.
        .with_device_lost(gpu.device_lost_flag())
        // Custom render passes key their GPU state on the device's
        // generation, which a rebuilt device never shares with the lost one.
        .with_device_generation(gpu.device_generation())
    }

    /// Rebuild the render context against a fresh device after device loss.
    /// Every cached GPU resource in the old context died with the old device,
    /// so the context is replaced wholesale; the layout key is dropped too so
    /// the next frame lays out from scratch.
    pub(crate) fn rebuild(&mut self, gpu: &Gpu) {
        // Captures read from the lost device's buffers fail; ones not yet
        // taken are served by the rebuilt device's next frame.
        self.capture
            .device_lost("the graphics device was reset before the frame was read");
        self.ctx = Self::make_ctx(gpu);
        self.layout.reset();
    }

    /// Paint one frame.
    ///
    /// `req.pending_resize` is applied here rather than in the `Resized` event
    /// arm: winit can deliver `Resized` from a modal drag-resize loop, and
    /// reconfiguring the surface between `get_current_texture` and `present`
    /// is a validation error. Applying the coalesced size at the top of the
    /// frame means a reconfigure can never land inside one.
    ///
    /// A frame the surface refuses is skipped with its retry arranged by
    /// [`schedule_skipped_frame`]. A surface that stays unusable past the
    /// retry budget is [`ShellError::Surface`], which ends the loop.
    pub(crate) fn paint<H: ShellHost>(
        &mut self,
        gpu: &mut Gpu,
        window: &Window,
        app: &mut App,
        host: &mut H,
        req: PaintRequest<'_>,
    ) -> Result<PaintOutcome, ShellError> {
        let PaintRequest {
            pending_resize,
            input_since_last_frame,
            capture,
        } = req;
        if let Some((w, h)) = pending_resize.take() {
            gpu.resize(w, h);
        }
        // Never zero: `Gpu` clamps the configured size to at least 1x1 and
        // ignores zero-sized resizes. (A minimized window with an
        // unconfigured surface is not painted at all — `ShellLoop::paint`
        // stops before this, see `redraw_schedule::paint_blocked`.)
        let (win_w, win_h) = (gpu.config().width, gpu.config().height);

        let started = Instant::now();
        let surface_frame = match gpu.try_acquire_frame().map_err(ShellError::Surface)? {
            FrameAcquire::Frame(frame) => frame,
            FrameAcquire::Skip(wake) => {
                schedule_skipped_frame(wake, || window.request_redraw());
                return Ok(PaintOutcome {
                    awaiting_event: matches!(wake, RetryWake::OnEvent),
                    retry_at: retry_deadline(wake, Instant::now()),
                    ..PaintOutcome::default()
                });
            }
            // A variant added by a later agg-gui-wgpu: skip, retry next frame.
            _ => {
                schedule_skipped_frame(RetryWake::Now, || window.request_redraw());
                return Ok(PaintOutcome::default());
            }
        };
        let view = surface_frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // Skip layout when nothing that feeds it changed (same surface size,
        // same DPI, same invalidation epoch) and no widget asked for one or to
        // be drawn (`LayoutTracker::needs_layout_for`).
        let next_layout_key = LayoutKey::for_surface(win_w, win_h);
        self.frames_painted += 1;
        let frame = Frame {
            width: win_w,
            height: win_h,
            device_scale: agg_gui::device_scale(),
            duration: self.last_duration,
            index: self.frames_painted,
            needs_layout: self.layout.needs_layout_for(app, next_layout_key),
            input_since_last_frame,
        };

        start_frame(host, app, &frame);

        // Taken after the surface handed out a texture, so a refused frame
        // leaves the app's capture requests queued for the next one.
        let capturing = self.capture.begin_frame();
        if capturing {
            let target = self.capture.target_view(&mut self.ctx, win_w, win_h);
            self.ctx.begin_frame(target);
        } else {
            self.ctx.set_surface_texture(surface_frame.texture.clone());
            self.ctx.begin_frame(view.clone());
        }
        host.paint(app, &mut self.ctx, &frame);
        self.layout.record(next_layout_key);
        self.ctx.end_frame();

        // After the render is submitted, before the surface texture goes back
        // to the compositor: the only window in which the frame can be copied
        // or read back.
        host.after_paint(&mut self.ctx, &frame);
        if capturing {
            self.capture.finish_frame(&mut self.ctx, &view);
        }

        if let Some(cfg) = capture {
            if should_capture(self.frames_painted, cfg.settle_frames) {
                let (rgba, w, h) = self.ctx.read_screenshot();
                let result = write_png(&cfg.path, &rgba, w, h);
                self.paint_presented_overlay(&surface_frame.texture, app, host, &frame);
                self.present(surface_frame);
                self.capture.poll(&self.ctx);
                result.map_err(ShellError::Screenshot)?;
                self.last_duration = started.elapsed();
                return Ok(PaintOutcome {
                    painted: true,
                    captured: true,
                    ..PaintOutcome::default()
                });
            }
        }

        self.paint_presented_overlay(&surface_frame.texture, app, host, &frame);
        // Drops the ctx's back-buffer clone before presenting (DX12 resize
        // fails otherwise) — see `WgpuGfxCtx::present`.
        self.present(surface_frame);
        // After `App::paint`, which clears draw requests: a read still in
        // flight asks for the frame that polls it again.
        self.capture.poll(&self.ctx);
        self.last_duration = started.elapsed();
        Ok(PaintOutcome {
            painted: true,
            captured: false,
            ..PaintOutcome::default()
        })
    }
}

impl Painter {
    /// Frames painted so far (presented, or refused only after painting).
    pub(crate) fn frames_painted(&self) -> u64 {
        self.frames_painted
    }

    /// The host's presented-only overlay ([`ShellHost::paint_presented_overlay`]),
    /// as a second pass over the finished frame: after every read-back of
    /// it, before present.
    fn paint_presented_overlay<H: ShellHost>(
        &mut self,
        texture: &wgpu::Texture,
        app: &App,
        host: &mut H,
        frame: &Frame,
    ) {
        if !host.wants_presented_overlay() {
            return;
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        paint_overlay_pass(&mut self.ctx, view, frame, |ctx| {
            host.paint_presented_overlay(app, ctx, frame)
        });
    }
}

/// One pass drawn over a finished frame: begun with
/// [`WgpuGfxCtx::begin_overlay_frame`], so no clear is queued and the pass
/// loads the frame's pixels; reset to the frame's size (identity transform,
/// physical pixels), `paint` draws, and the pass is flushed.
pub(crate) fn paint_overlay_pass(
    ctx: &mut WgpuGfxCtx,
    view: wgpu::TextureView,
    frame: &Frame,
    paint: impl FnOnce(&mut WgpuGfxCtx),
) {
    ctx.begin_overlay_frame(view);
    ctx.reset(frame.width as f32, frame.height as f32);
    paint(ctx);
    ctx.end_frame();
}

/// Arrange the retry for a frame the surface refused, then drop the
/// immediate draw request.
///
/// `Gpu::try_acquire_frame` says when to come back ([`RetryWake`]); the
/// shell owns the loop, so it turns that into a wake: `Now` → a window
/// redraw, `After(d)` → an agg-gui draw deadline (which `about_to_wait`
/// turns into `ControlFlow::WaitUntil`), `OnEvent` → nothing (an occluded
/// window is woken by `WindowEvent::Occluded(false)`).
///
/// The immediate request is cleared because only `App::paint` clears it and
/// a skipped frame never gets there: left set, `wants_draw()` stays true and
/// the loop sits in `ControlFlow::Poll`, spinning while a failed surface
/// configure backs off. The narrow clear leaves scheduled deadlines and
/// pending cross-thread wakeups alone.
pub(crate) fn schedule_skipped_frame(wake: RetryWake, request_redraw: impl FnOnce()) {
    match wake {
        RetryWake::Now => request_redraw(),
        RetryWake::After(delay) => agg_gui::animation::request_draw_after(delay),
        RetryWake::OnEvent => {}
        // A wake kind added by a later agg-gui-wgpu: retrying on the next
        // frame can cost a few wasted frames but never strands the window.
        _ => request_redraw(),
    }
    agg_gui::animation::clear_immediate_draw_request();
}

/// When a skipped frame's retry is due, for a backed-off surface configure
/// (`RetryWake::After`); `None` for the wakes that do not hold the loop.
pub(crate) fn retry_deadline(wake: RetryWake, now: Instant) -> Option<Instant> {
    match wake {
        RetryWake::After(delay) => Some(now + delay),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{retry_deadline, schedule_skipped_frame};
    use agg_gui::animation;
    use agg_gui_wgpu::RetryWake;
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    /// Animation state is thread-local; start each test from a clean slate
    /// with a pending immediate request, as a frame the app asked for.
    fn app_wants_a_frame() {
        animation::clear_draw_request();
        animation::request_draw();
    }

    #[test]
    fn retry_now_requests_a_redraw() {
        app_wants_a_frame();
        let redraws = Cell::new(0);
        schedule_skipped_frame(RetryWake::Now, || redraws.set(redraws.get() + 1));
        assert_eq!(redraws.get(), 1, "an immediate retry needs a redraw");
        assert!(
            !animation::peek_draw_signals().0,
            "the immediate request must be dropped, or the loop polls"
        );
        assert_eq!(animation::peek_next_draw_deadline(), None);
    }

    #[test]
    fn retry_after_schedules_a_deadline_instead_of_polling() {
        app_wants_a_frame();
        let delay = Duration::from_millis(400);
        let before = Instant::now();
        let redraws = Cell::new(0);
        schedule_skipped_frame(RetryWake::After(delay), || redraws.set(redraws.get() + 1));
        let after = Instant::now();
        assert_eq!(redraws.get(), 0, "a backed-off retry must not redraw now");
        assert!(
            !animation::peek_draw_signals().0,
            "the immediate request must be dropped, or the loop polls"
        );
        let deadline = animation::peek_next_draw_deadline().expect("retry deadline armed");
        assert!(deadline >= before + delay && deadline <= after + delay);
    }

    #[test]
    fn retry_on_event_arranges_nothing() {
        app_wants_a_frame();
        let redraws = Cell::new(0);
        schedule_skipped_frame(RetryWake::OnEvent, || redraws.set(redraws.get() + 1));
        assert_eq!(redraws.get(), 0);
        assert!(!animation::peek_draw_signals().0);
        assert_eq!(animation::peek_next_draw_deadline(), None);
    }

    #[test]
    fn only_a_backed_off_retry_reports_a_deadline() {
        let now = Instant::now();
        let d = Duration::from_millis(200);
        assert_eq!(retry_deadline(RetryWake::After(d), now), Some(now + d));
        assert_eq!(retry_deadline(RetryWake::Now, now), None);
        assert_eq!(retry_deadline(RetryWake::OnEvent, now), None);
    }

    #[test]
    fn skipped_frame_keeps_an_animation_deadline() {
        // A running animation's next tick must survive a refused frame.
        app_wants_a_frame();
        animation::request_draw_after(Duration::from_secs(60));
        let deadline = animation::peek_next_draw_deadline();
        schedule_skipped_frame(RetryWake::OnEvent, || {});
        assert_eq!(animation::peek_next_draw_deadline(), deadline);
    }
}
