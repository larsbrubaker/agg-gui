//! Shared code of the live device-loss tests (`lost_device_mid_frame_tests`,
//! `lost_device_mid_frame_software_tests`, `panic_mid_frame_teardown_tests`),
//! pulled into each with `#[path]`: a real window opened through
//! [`ShellSession`], a [`ProbeHost`] that loses the device or panics in the
//! middle of a frame on request, the device-loss scenario, the frame pump,
//! the log sink and the `main` report.
//!
//! The device-loss scenario loses the window's device twice in one session,
//! and expects one GPU rebuild and more presented frames after each:
//! - **between frames**: from the test body, between two pumps, with no
//!   frame in flight;
//! - **in the middle of a frame**: with the window's surface texture
//!   acquired: [`ShellHost::after_paint`] runs after the frame's submit and
//!   before its present ([`ShellHost::paint`], which the panic test panics
//!   in, runs before both).
//!
//! It also **resizes** the window twice, after the warm-up and after the
//! second rebuild, and expects frames of the new size with no rebuild. On
//! Vulkan `agg_gui_wgpu::Gpu` keeps a handle to the last acquired frame's
//! texture between frames (so it can destroy it before the surface is
//! released); on DX12 such a handle breaks the swap chain's reconfigure, so
//! the phase shows that a reconfigure with that handle held still works on
//! Vulkan, and that DX12, where nothing is held, is unaffected.
//!
//! The production code these tests pin is what owns the surface and its
//! texture across a loss or a panic: `agg_gui_wgpu::Gpu` (its surface) and
//! the shell's `ShellLoop::recover_lost_device` and `ShellLoop::finish`,
//! which drop it.
//!
//! The loss is [`agg_gui_wgpu::DeviceLostFlag::simulate_loss`]: the device
//! is invalid at once and its flag raised at once, as after a driver-reported
//! loss, with no poll to release the acquired texture behind the shell's
//! back. No handle of the test's keeps a lost device alive across its
//! rebuild: the probe's copy of the current device is taken out and dropped
//! before each loss.
//!
//! [`install_log_sink`] prints the warnings and errors of every crate (the
//! shell's rebuild line, agg-gui-wgpu's uncaptured errors, wgpu-hal's own
//! swap-chain errors) to stderr, so a failing run's log says what failed.
//!
//! Where no window, GPU or painted frame can come up (no display, no
//! adapter, a locked desktop) a test says why and passes.

// Each test binary uses a different part of this module.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agg_gui::widgets::FlexColumn;
use agg_gui::App;
use agg_gui_shell::winit::dpi::PhysicalSize;
use agg_gui_shell::{default_paint, Frame, Gpu, ShellConfig, ShellHost, ShellSession, WgpuGfxCtx};
use agg_gui_wgpu::{DeviceLostFlag, UncapturedErrors};

/// Prints every warning and error, from any target, to stderr.
struct StderrSink;

impl log::Log for StderrSink {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let level = record.level().as_str().to_ascii_lowercase();
            eprintln!("[{level} {}] {}", record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

static SINK: StderrSink = StderrSink;

/// Print every `log` warning and error to stderr as `[level target]
/// message`. Call once, first thing in `main`.
pub fn install_log_sink() {
    if log::set_logger(&SINK).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

/// The message [`ProbeHost::paint`] panics with when armed.
pub const PAINT_PANIC: &str = "the test's own panic in the middle of a frame";

/// What the test and its host share.
#[derive(Default)]
pub struct Probe {
    /// One-shot: lose the device in the next frame's `after_paint`.
    pub arm_loss: Cell<bool>,
    /// The device was lost in the middle of a frame.
    pub lost: Cell<bool>,
    /// One-shot: panic in the next frame's `paint`.
    pub arm_panic: Cell<bool>,
    /// How many times the shell rebuilt the GPU.
    pub rebuilds: Cell<u32>,
    /// The index of the last frame `after_paint` saw.
    pub last_frame: Cell<u64>,
    /// The surface size (physical pixels) of that frame.
    pub last_size: Cell<(u32, u32)>,
    /// `last_frame` when the GPU was last rebuilt: the last frame painted
    /// on the lost device.
    pub frame_at_rebuild: Cell<u64>,
    /// The window's current device and its loss flag, for a loss from the
    /// test body. Set when the window opens and at every rebuild; taken
    /// out (and dropped) before any loss, so no copy here keeps a lost
    /// device alive across its rebuild.
    pub current: RefCell<Option<(Arc<wgpu::Device>, DeviceLostFlag)>>,
    /// The current device's uncaptured-error record (it holds no device):
    /// a recovery or a resize that its device rejects work in fails the
    /// phase. Replaced at every rebuild, so a lost device's errors (frames
    /// on a dead device may report some) are never counted.
    pub errors: RefCell<UncapturedErrors>,
}

impl Probe {
    /// Keep `gpu`'s device, flag and error record as the current ones.
    fn keep_current(&self, gpu: &Gpu) {
        *self.current.borrow_mut() =
            Some((Arc::clone(gpu.device()), gpu.device_lost_flag().clone()));
        *self.errors.borrow_mut() = gpu.uncaptured_errors().clone();
    }

    /// `Err` (prefixed with `phase`) when the current device reported an
    /// uncaptured error.
    fn check_no_errors(&self, phase: &str) -> Result<(), String> {
        let errors = self.errors.borrow();
        match errors.count() {
            0 => Ok(()),
            count => Err(format!(
                "{phase}: the current device reported {count} uncaptured error(s), the last: {}",
                errors.last().unwrap_or_default()
            )),
        }
    }

    /// Drop the kept device and flag, before a loss.
    pub fn forget_current(&self) {
        drop(self.current.borrow_mut().take());
    }
}

/// The window's host: loses the device or panics when the test arms it.
pub struct ProbeHost {
    probe: Rc<Probe>,
}

impl ShellHost for ProbeHost {
    fn paint(&mut self, app: &mut App, ctx: &mut WgpuGfxCtx, frame: &Frame) {
        if self.probe.arm_panic.replace(false) {
            panic!("{PAINT_PANIC}");
        }
        default_paint(app, ctx, frame);
    }

    fn after_paint(&mut self, ctx: &mut WgpuGfxCtx, frame: &Frame) {
        self.probe.last_frame.set(frame.index);
        self.probe.last_size.set((frame.width, frame.height));
        if self.probe.arm_loss.replace(false) {
            ctx.device_lost().simulate_loss(ctx.device());
            self.probe.lost.set(true);
            // Printed here: the recovery that follows can run in the same
            // pump, before the test body sees the loss.
            println!("device lost in the middle of frame {}", frame.index);
        }
    }

    fn on_gpu_rebuilt(&mut self, _app: &mut App, gpu: &Gpu) {
        self.probe.rebuilds.set(self.probe.rebuilds.get() + 1);
        self.probe.frame_at_rebuild.set(self.probe.last_frame.get());
        self.probe.keep_current(gpu);
    }
}

/// How a test ended when it did not fail.
pub enum Outcome {
    Passed,
    Skipped(String),
}

/// Open a small window rendering through `ProbeHost`, on the software
/// adapter when `software`, printing the adapter it renders on. `Err` is a
/// skip: why no window could come up.
pub fn open(title: &str, software: bool) -> Result<(ShellSession<ProbeHost>, Rc<Probe>), String> {
    let probe = Rc::new(Probe::default());
    let host = ProbeHost {
        probe: Rc::clone(&probe),
    };
    let config = ShellConfig::new(title)
        .with_logical_size(320.0, 240.0)
        .with_force_fallback_adapter(software);
    let session = ShellSession::open(config, move |init| {
        let adapter = init.gpu().adapter();
        println!("adapter: {adapter}");
        if adapter.backend != wgpu::Backend::Vulkan {
            println!(
                "note: not a Vulkan adapter, so agg-gui-wgpu's Vulkan frame-in-flight guard \
                 is not exercised in this run"
            );
        }
        host.probe.keep_current(init.gpu());
        Ok((App::new(Box::new(FlexColumn::new())), host))
    })
    .map_err(|error| format!("no live window can come up here ({error})"))?;
    Ok((session, probe))
}

/// Force a frame and run the event loop once.
pub fn pump_forced<H: ShellHost>(session: &mut ShellSession<H>) -> bool {
    agg_gui::animation::request_draw();
    session.window().request_redraw();
    session.pump(Some(Duration::from_millis(10)))
}

/// Force frames until `done`, the loop exits, or `limit` passes. Returns
/// whether `done` held.
pub fn pump_until<H: ShellHost>(
    session: &mut ShellSession<H>,
    limit: Duration,
    mut done: impl FnMut(&ShellSession<H>) -> bool,
) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if done(session) {
            return true;
        }
        if !pump_forced(session) {
            return done(session);
        }
    }
    done(session)
}

/// Paint at least two frames after opening. `Err` is a skip: the window
/// never painted (occluded, a locked desktop).
pub fn warm_up<H: ShellHost>(session: &mut ShellSession<H>) -> Result<(), String> {
    let start = session.presented_frames();
    if pump_until(session, Duration::from_secs(20), |s| {
        s.presented_frames() >= start + 2
    }) {
        Ok(())
    } else {
        Err(format!(
            "the window painted {} frame(s) in 20 s after opening (occluded or locked desktop?)",
            session.presented_frames() - start
        ))
    }
}

/// Pump until the GPU was rebuilt once more than `rebuilds_before` and two
/// more frames were presented after the rebuild. `phase` names the loss in
/// the failure messages.
fn expect_rebuild(
    session: &mut ShellSession<ProbeHost>,
    probe: &Probe,
    phase: &str,
    rebuilds_before: u32,
) -> Result<(), String> {
    let recovered = pump_until(session, Duration::from_secs(30), |s| {
        probe.rebuilds.get() > rebuilds_before
            && s.presented_frames() >= probe.frame_at_rebuild.get() + 2
    });
    if let Some(error) = session.take_error() {
        return Err(format!("{phase}: the shell failed after the loss: {error}"));
    }
    if session.has_exited() {
        return Err(format!("{phase}: the shell's loop exited after the loss"));
    }
    let rebuilds = probe.rebuilds.get() - rebuilds_before;
    if !recovered {
        return Err(format!(
            "{phase}: no recovery within 30 s: {rebuilds} rebuild(s), {} frame(s) presented, \
             last frame on the lost device {}",
            session.presented_frames(),
            probe.frame_at_rebuild.get()
        ));
    }
    if rebuilds != 1 {
        return Err(format!(
            "{phase}: one loss must rebuild the GPU once, not {rebuilds} times"
        ));
    }
    probe.check_no_errors(phase)?;
    println!(
        "{phase}: rebuilt once; {} frame(s) presented after the rebuild",
        session.presented_frames() - probe.frame_at_rebuild.get()
    );
    Ok(())
}

/// Resize the window to a size it does not have, and pump until frames of
/// that size are presented: the window reports the new size, a frame of it
/// was painted (the surface was reconfigured), and two more frames were
/// presented after that, with no GPU rebuild. A window manager that never
/// applies the size is noted, not failed, but frames must keep coming.
fn expect_resize(
    session: &mut ShellSession<ProbeHost>,
    probe: &Probe,
    phase: &str,
) -> Result<(), String> {
    let old = session.window().inner_size();
    let target = [
        PhysicalSize::new(400u32, 300u32),
        PhysicalSize::new(480, 360),
    ]
    .into_iter()
    .find(|size| size.width != old.width && size.height != old.height)
    .unwrap_or(PhysicalSize::new(old.width + 80, old.height + 60));
    let rebuilds_before = probe.rebuilds.get();
    let requested_at = session.presented_frames();
    let _ = session.window().request_inner_size(target);
    let mut resized_at: Option<u64> = None;
    let done = pump_until(session, Duration::from_secs(20), |s| {
        if resized_at.is_none()
            && s.window().inner_size() == target
            && probe.last_size.get() == (target.width, target.height)
        {
            resized_at = Some(probe.last_frame.get());
        }
        resized_at.is_some_and(|at| s.presented_frames() >= at + 2)
    });
    if let Some(error) = session.take_error() {
        return Err(format!(
            "{phase}: the shell failed after the resize: {error}"
        ));
    }
    if session.has_exited() {
        return Err(format!("{phase}: the shell's loop exited after the resize"));
    }
    if probe.rebuilds.get() != rebuilds_before {
        return Err(format!(
            "{phase}: a resize rebuilt the GPU ({} rebuild(s))",
            probe.rebuilds.get() - rebuilds_before
        ));
    }
    probe.check_no_errors(phase)?;
    let presented = session.presented_frames();
    match resized_at {
        Some(at) if done => {
            println!(
                "{phase}: {}x{} -> {}x{}; {} frame(s) presented after the first frame \
                 of the new size",
                old.width,
                old.height,
                target.width,
                target.height,
                presented - at
            );
            Ok(())
        }
        Some(at) => Err(format!(
            "{phase}: {}x{} -> {}x{} applied, but only {} frame(s) presented after it in 20 s",
            old.width,
            old.height,
            target.width,
            target.height,
            presented - at
        )),
        None if presented >= requested_at + 2 => {
            let now = session.window().inner_size();
            println!(
                "note: {phase}: the window manager did not apply {}x{} (the window is {}x{}, \
                 the last frame {:?}); {} frame(s) presented since the request",
                target.width,
                target.height,
                now.width,
                now.height,
                probe.last_size.get(),
                presented - requested_at
            );
            Ok(())
        }
        None => Err(format!(
            "{phase}: no new size applied and only {} frame(s) presented in 20 s after asking for \
             {}x{} (was {}x{})",
            presented - requested_at,
            target.width,
            target.height,
            old.width,
            old.height
        )),
    }
}

/// The device-loss scenario (see the module docs): resize the window, lose
/// the device between frames, then in the middle of a frame (surface texture acquired, frame
/// submitted, not yet presented); after each the shell must rebuild the GPU
/// once and go on presenting frames.
pub fn lost_device_mid_frame(title: &str, software: bool) -> Result<Outcome, String> {
    let (mut session, probe) = match open(title, software) {
        Ok(opened) => opened,
        Err(why) => return Ok(Outcome::Skipped(why)),
    };
    if let Err(why) = warm_up(&mut session) {
        return Ok(Outcome::Skipped(why));
    }
    expect_resize(&mut session, &probe, "resized after warm-up")?;

    // Between frames: the test's own copies of the device go before the
    // shell's next frame finds the loss.
    let phase = "lost between frames";
    let rebuilds_before = probe.rebuilds.get();
    let Some((device, flag)) = probe.current.borrow_mut().take() else {
        return Err(format!("{phase}: the probe has no current device"));
    };
    flag.simulate_loss(&device);
    drop(device);
    drop(flag);
    println!(
        "device lost between frames, after frame {}",
        probe.last_frame.get()
    );
    expect_rebuild(&mut session, &probe, phase, rebuilds_before)?;

    // In the middle of a frame. The next frame's `recover_lost_device`
    // drops the `Gpu`, whose surface the lost frame acquired a texture of;
    // that frame can come in the same pump as the lost one.
    let phase = "lost in the middle of a frame";
    let rebuilds_before = probe.rebuilds.get();
    probe.forget_current();
    probe.arm_loss.set(true);
    if !pump_until(&mut session, Duration::from_secs(20), |_| probe.lost.get()) {
        return Err(format!(
            "{phase}: the armed frame never reached after_paint to lose the device"
        ));
    }
    expect_rebuild(&mut session, &probe, phase, rebuilds_before)?;
    expect_resize(&mut session, &probe, "resized after the rebuilds")?;

    session.force_close();
    session.pump(Some(Duration::ZERO));
    drop(session);
    Ok(Outcome::Passed)
}

/// The text of a panic's payload.
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "<a panic payload that is not text>".to_owned()
    }
}

/// `main`'s report: the test line, and its exit code.
pub fn report(name: &str, result: Result<Outcome, String>) -> ExitCode {
    match result {
        Ok(Outcome::Passed) => {
            println!("test {name} ... ok");
            ExitCode::SUCCESS
        }
        Ok(Outcome::Skipped(why)) => {
            println!("skipped: {why}");
            println!("test {name} ... ok (skipped)");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("test {name} ... FAILED: {message}");
            ExitCode::FAILURE
        }
    }
}
