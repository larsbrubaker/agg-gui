# Changelog

All notable changes to this crate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [Unreleased]

### Added

- Key events tell which key they are of (`agg_gui::physical_key`). Requires agg-gui 0.11.3.

## [0.13.0] - 2026-12-30

### Added

- Screen readers can read text by character, word and line, follow its caret and selection, select
  in it and replace it: the shell passes on the texts `agg_gui::access` reports. Its log names a
  request but never what it carries, which may be a password.
- Screen readers announce what `agg_gui::access` marks as `live`, politely.
- Screen readers are told of tabs and tab lists as such.
- A `Table`'s rows, cells and column headers are passed on to screen readers. AccessKit does not pass
  on whether a table's row is selected on Windows and macOS.

### Changed

- Requires agg-gui 0.11 and agg-gui-wgpu 0.13.

## [0.12.0] - 2026-12-26

### Added

- Screen readers can read and operate an agg-gui window: the shell hands `agg_gui::access`'s tree
  to the platform through AccessKit (NSAccessibility, UI Automation, AT-SPI) and carries out what
  they ask for. While none is running the app's widgets are not walked. It is the new Cargo
  feature `accessibility`, on by default, and the crate's first default feature: an app that sets
  `default-features = false` names it to have it (`features = ["accessibility"]`). A menu row's
  shortcut is sent as part of its description, since AccessKit's own field for it reaches no
  platform yet.
- `ShellSession::window_occluded()`: whether the OS last reported the window as not on show
  (covered, hidden, minimized, another desktop, a locked screen). A covered window presents no
  frames on macOS until it is shown again, so a live test that waits for frames can leave that
  time out of its limit instead of failing.

### Changed

- Requires agg-gui 0.10 and agg-gui-wgpu 0.12.
- The window is shown as the event loop handles its first event, with its first frame already
  painted as before; it was shown just before the loop began. `run` behaves the same to an app.
  `ShellSession::open` now returns with the window still hidden, and the first
  `ShellSession::pump` shows it: a test that looks at the window on screen, or waits for its
  focus, pumps first. Don't call `set_visible(true)` on the window in the builder closure: a
  window already shown when the loop starts gets no accessibility tree (a warning is logged).

### Fixed

- A draw scheduled from `ShellHost::on_frame` (`animation::request_draw_after`,
  `schedule_draw_after`) always gets its frame. One re-armed there while the last deadline was
  due, or that came due before the paint, was dropped, and the window slept until the next input.
- On macOS, a `ShellSession` window resized between two pumps (`Window::request_inner_size`,
  maximize, fullscreen) is painted at its new size from the next pump. winit sent `Resized`
  inside the resizing call, where a session was not listening, so the shell went on painting
  frames of the old size, stretched over the resized window.
- An occluded surface that requests an event wake no longer spins the event
  loop while animations, continuous drawing or a screenshot are pending.
  Timed UI actions and the screenshot timeout still wake the loop.

## [0.11.0] - 2026-12-12

### Changed

- **Breaking:** agg-gui-shell requires agg-gui 0.9.0 and agg-gui-wgpu 0.11.0 (it required 0.8.0
  and 0.10.1), whose `TextAreaScrollInfo::source_line_rows` became the query methods
  `first_row_of_line` / `line_count` and whose scroll bars are visible by default. An app moves to
  agg-gui 0.9.0 with it; agg-gui's 0.9.0 entry has the migration.

## [0.10.1]

### Fixed

- On Vulkan, a device lost in the middle of a frame is rebuilt and the window repaints, where the
  shell panicked; a panic in the middle of a frame unwinds instead of aborting the process.
- On DX12, a lost device is rebuilt, where the rebuild failed with `configure wgpu surface: ...
  Invalid surface` and the app exited: Windows refused a second swap chain for the window while
  the lost device still held the first one's buffers.

### Changed

- agg-gui-shell requires agg-gui-wgpu 0.10.1 (it required 0.10.0), for
  `Gpu::release_for_rebuild`.

## [0.10.0]

### Changed

- **Breaking:** agg-gui-shell requires agg-gui 0.8.0 and agg-gui-wgpu 0.10.0 (it required 0.7.0
  and 0.9.0), whose on-screen keyboard has a suggestion strip and whose `TextInputHints` has a new
  `autocorrect` field. An app moves to agg-gui 0.8.0 with it.

## [0.9.0]

### Changed

- **Breaking:** agg-gui-shell requires agg-gui 0.7.0 and agg-gui-wgpu 0.9.0 (it required 0.6.0
  and 0.8.0), whose on-screen keyboard rises only after a finger's or a pen's press. An app moves
  to agg-gui 0.7.0 with it. A pen on Windows already arrives as touches (winit reports pen pointers
  as `Touch` events), so it raises the keyboard; on macOS winit reports a tablet pen as a mouse,
  which this shell can't tell apart.

## [0.8.0]

### Changed

- **Breaking:** agg-gui-shell requires agg-gui 0.6.0 and agg-gui-wgpu 0.8.0 (it required 0.5.21
  and 0.7.3), which build on agg-rust 2.0.0. An app moves to agg-gui 0.6.0 with it, and to
  agg-rust 2.0.0 if it depends on agg-rust itself.
- On Windows, the shell's reads of the desktop's settings (the tooltip hover time, the
  double-click time and rectangle, the cursor position during a file drop, font smoothing, remote
  session and display rotation) go through the new `agg-os` crate, which it now depends on there,
  in place of its own `windows-sys` calls. No change in behavior; the same windows-sys 0.52 is
  built.
- On macOS, the native menu bar's Objective-C class (the menus' delegate and the items' action
  target) and the `application:openFiles:` hook for OS-delivered open requests now live in
  `agg-os` (its `app-menu` and `open-files` features), which the shell now depends on there too.
  The shell has no unsafe code left and forbids it. No change in behavior.

## [0.7.2] - 2026-11-22

The first release on crates.io since 0.5.2: it also carries 0.6.0 to 0.7.1, which were not
published on their own.

### Added

- The native shell serves `agg_gui::frame_capture`: an app can ask for the next frame (or a
  region of it) as RGBA pixels from any widget, with no `--screenshot` flag and no `COPY_SRC`
  window surface. Only the asked-for frame renders offscreen and is blitted to the window
  (agg-gui-wgpu's `FrameCaptureService`); a device rebuild fails the captures in flight.

## [0.7.1] - 2026-11-19

### Changed

- A frame lays the tree out when a widget in it asked to be drawn (`Widget::needs_draw`), as well
  as when its layout key changed or a layout was requested (agg-gui 0.5.17,
  `LayoutTracker::needs_layout_for`): a widget that steps an animation or a status in `layout`
  keeps moving now that a layout no longer asks for the next frame itself. Such a frame leaves the
  invalidation epoch alone.

## [0.7.0] - Unreleased

### Changed

- **Breaking:** built on agg-gui-wgpu 0.7.0. This crate re-exports its
  `WgpuGfxCtx`, `Gpu`, `GpuInitError`, `CopySrc` and `gpu_budget`, so they are
  now agg-gui-wgpu 0.7's: a consumer that names agg-gui-wgpu itself (for
  `SsaaFramebuffer`, whose blits now take the queue, or anything else) moves
  it to 0.7 too, or its types will not match the shell's.
- A frame painted on a lost device no longer panics in the SSAA blit or the
  tumble cube (agg-gui-wgpu 0.7.0): the frame is lost and the shell rebuilds
  the device on the next one, as it already did.
- The shell's render context is given the device's `DeviceLostFlag`, so its
  screenshot read-backs return empty on a lost device instead of panicking,
  and custom render passes see the loss as `WgpuCustomRenderCtx::device_lost`.

## [0.6.0] - 2026-10-29

### Changed

- **Breaking:** built on agg-gui-wgpu 0.6.0, whose types this crate
  re-exports (`Gpu`, `GpuInitError`, `CopySrc`, `WgpuGfxCtx`, `gpu_budget`),
  so their 0.6.0 changes reach this crate's API. A consumer that names
  agg-gui-wgpu itself moves it to 0.6 too; one that sets
  `default-features = false` on agg-gui-wgpu and renders through WebGL2
  enables its `webgl` feature.
- The tumble cube and every other custom render pass on agg-gui-wgpu rebuild
  their GPU state after this shell rebuilds a lost device (agg-gui-wgpu
  0.6.0), and the buffers agg-gui-wgpu lets go are destroyed rather than
  left to the browser's garbage collector.

### Added

- The window's render context records its device's generation
  (`Gpu::device_generation`, new for every device-loss rebuild), so custom
  render passes see `WgpuCustomRenderCtx::device_generation`.
- The window's render context records the GPU's adapter, so custom render
  passes see `WgpuCustomRenderCtx::adapter` and `downlevel`.
- `ShellSession`: the window, GPU and app `run` brings up, with the event
  loop pumped by the caller (`pump(timeout)` over winit's `pump_events`)
  instead of owning the thread, for a test that drives a real window step by
  step (agg-gui-automation's `LiveDriver`). It runs the same event handling
  as `run`, and adds `send_simulated` (input through the window's
  `InputForwarder`, never gated), `queue_window_event` and
  `queue_platform_input` (OS events for the next pump, through the shell's own
  winit arms and real-input gate), `set_platform_input_enabled` and
  `set_platform_deactivation_enabled` (agg-sharp's `RealInputIgnored` and
  `DesktopDeactivationIgnored`), `request_close` (vetoable), `force_close`,
  and `presented_frames`. A session keeps agg-gui's in-process clipboard.

- `ShellHost::wants_presented_overlay` / `paint_presented_overlay` (default
  off): a second pass over the finished frame after every read-back of it
  (`after_paint`, a configured screenshot) and before present, so what it
  draws is on screen and never in a capture.

- `ShellHost::on_open_files(&mut self, app, paths: Vec<PathBuf>)` (macOS): the
  OS asked the app to open files (Finder double-click, Open With, a drop on the
  Dock icon, `open` while running). The shell adds `application:openFiles:` to
  winit's app delegate at run time, so no C or Objective-C source is needed;
  paths that arrive during start-up are queued and delivered on the first idle
  pass. Windows and Linux pass files as process arguments and never call it.
  The `objc2-foundation` dependency gains `NSArray`.

- Window position persistence: `WindowBoundsStore::load_position` and
  `save_position` (default methods, so existing stores keep compiling) carry a
  `SavedPosition { x, y }` (outer top-left, physical px). The shell restores it
  in `run`, clamped onto a connected monitor so a window last left on an
  unplugged display reopens on a visible one, tracks `WindowEvent::Moved`
  (ignoring maximized, fullscreen and minimized windows), and saves it on the
  same idle, no-button-held cadence as the size and once on exit.
  `ShellInit::restored_position` reports what the store returned.

- Window activation: winit's `WindowEvent::Focused` reaches the app as
  `App::on_window_activated` / `App::on_window_deactivated` (through the
  input forwarder, so an automation run with real input off ignores it). A
  drag in progress when the window deactivates ends with
  `Event::MouseCaptureLost`.

- `ShellConfig::force_fallback_adapter` / `with_force_fallback_adapter`: the
  window renders on wgpu's software (fallback) adapter, for a user whose GPU
  driver is broken; a device rebuilt after a loss keeps the choice. With no
  fallback adapter, `run` ends with
  `ShellError::Gpu(GpuInitError::NoFallbackAdapter)`.

- `WindowsLcdDisplayEnvironmentProvider`: agg-sharp's Windows reader for LCD
  subpixel detection (`SPI_GETFONTSMOOTHING`, `SPI_GETFONTSMOOTHINGTYPE`,
  `SPI_GETFONTSMOOTHINGORIENTATION`, `SM_REMOTESESSION` and the primary
  display's rotation), feeding `agg_gui::lcd_display_detection`. Off Windows it
  answers "cannot say". The `windows-sys` dependency gains `Win32_Graphics_Gdi`.

- The device is built within agg-sharp's 15 s start-up budget (`run` ends with
  `ShellError::Gpu(GpuInitError::StartupTimedOut)` instead of hanging), and
  the close releases it within the 5 s teardown budget
  (`Gpu::release_within_budget`). `GpuInitError` and `gpu_budget` are
  re-exported.

- winit `HoveredFile` / `HoveredFileCancelled` are forwarded to
  `App::on_file_drag_hover` / `App::on_file_drag_leave`: each hover carries
  every path of the drag seen so far, at the live cursor position, and a
  `CursorMoved` during the drag (where the platform reports one) re-sends the
  hover at the new position. A drop clears the drag.

### Changed

- `run` switches agg-gui to the system clipboard at startup
  (`agg_gui::clipboard::use_system_clipboard`, which agg-gui now requires
  before it touches the OS clipboard) and closes that connection
  (`release_system_clipboard`) when `run` returns, on every exit path, so copied text
  outlives the app under an X11 clipboard manager. Apps on the shell keep the
  system clipboard with no change.

- `Frame::needs_layout` is also `true` while a widget's
  `agg_gui::animation::request_layout()` is pending, so a request made during
  layout gets the next frame laid out even when the size, scale and
  invalidation epoch are unchanged.

### Fixed

- Every frame starts from the theme's background: an area no widget paints
  shows the background, never the swap-chain image's previous contents. The
  presented-overlay pass (`ShellHost::paint_presented_overlay`) begins with
  `WgpuGfxCtx::begin_overlay_frame`, so it still keeps the frame's pixels.

## [0.5.2] - 2026-09-28

### Added

- `ShellError::Surface` — the window's surface stayed unusable for the whole
  swap-chain configure retry budget (see agg-gui-wgpu's
  `GpuConfig::surface_retry_budget`); the shell exits with it instead of
  showing a black window forever.

### Changed

- Frames are acquired with `Gpu::try_acquire_frame`. A refused frame arranges
  its retry from the `RetryWake` (`Now` → window redraw, `After` → a draw
  deadline, `OnEvent` → nothing) and drops the immediate draw request, so a
  reactive loop no longer sits in `ControlFlow::Poll` while the surface backs
  off. While a configure retry is backing off the loop waits for it
  (`WaitUntil`) even in `RedrawPolicy::Continuous` or with a capture pending.
- While the window is minimized *and* its surface is unconfigured (a
  configure-failure run in progress), the paint is skipped entirely — no
  acquire or configure, so no retry budget is spent against the minimized
  window — and continuous mode stops polling; restoring (a nonzero
  `Resized`) repaints and resumes the retries. A minimized window whose
  surface is configured paints and polls exactly as before.
- `WindowEvent::Occluded(false)` requests a redraw, since an occluded skip
  (`RetryWake::OnEvent`) schedules no retry of its own.

### Fixed

- Frames are presented through `WgpuGfxCtx::present`, which releases the
  context's stashed back-buffer handle first — the cause of the DX12 resize
  crash (`Surface::configure` panicking with "Invalid surface").

## [0.5.1] - 2026-08-26

### Added

- `ShellHost::on_close_requested` — called when the user asks the OS window to
  close (title-bar ×, Alt+F4). Return `false` to keep the app running; the
  seam an unsaved-changes gate needs (prompt Save / Discard / Cancel, or defer
  and finish the close from `on_idle` via `ShellControl::request_exit` once an
  asynchronous save lands). Defaults to `true`, so existing hosts are
  unchanged. Needed by AtomArtist's close gate; every document-editing app
  wants the same seam.
- `WindowEvent::DroppedFile` is now forwarded to `App::on_file_dropped`, one
  call per dropped file, at the live OS cursor position on Windows — winit's
  OLE drop path emits no `CursorMoved` during the drag and discards the drop
  point, so the tracked cursor is stale there (ported from AtomArtist's shell,
  which carried the `GetCursorPos` workaround). Other platforms use the
  tracked cursor.
- `ShellConfig::with_optional_features` — pass-through to
  `agg_gui_wgpu::GpuConfig::with_optional_features`: device features requested
  only when the adapter offers them.

## [0.5.0] - 2026-08-25

### Added

- **Initial release.** `agg-gui-shell` is the native platform shell —
  winit window, event loop, and wgpu present — extracted so apps stop copying
  a demo's event loop. Versioned in lockstep with `agg-gui` 0.5. It is the
  union of the two hand-rolled shells that existed in the agg-gui repo, each of
  which had fixes the other lacked:
  - `run` with a builder closure that constructs the app *after* the window and
    GPU exist, and a `ShellHost` trait for everything the app wants to do
    around a frame (per-frame tick with the previous frame's duration, custom
    frame body, GPU read-back before `present`, geometry changes, idle work,
    device-loss invalidation, exit hook).
  - `ShellConfig` — title (owned `String`), logical or physical initial size,
    minimum size, RGBA window icon, maximized, fullscreen-at-start,
    `RedrawPolicy`, `CopySrc` and present-mode passthrough, OS tooltip timings
    (Windows `SPI_GETMOUSEHOVERTIME`), and deterministic screenshot capture.
  - `WindowBoundsStore` + `sanitize_restored_window_size` — window-bounds
    persistence in physical pixels, sanitised against the real monitor and the
    GPU limit, saved only when the bounds changed and no mouse button is held.
  - Input: key-**up** as well as key-down, raw touch, cursor-leave, the
    shift→horizontal wheel remap, and no sign flipping of wheel deltas.
  - The agg-gui host waker, installed only after the window and GPU came up and
    cleared on every exit path, and `ShellControl::request_exit` /
    `request_relaunch`.
  - Device-loss recovery: `agg_gui_wgpu::Gpu::device_lost()` is polled every
    frame, and a lost device is rebuilt (device, surface, render context) with
    `ShellHost::on_gpu_rebuilt` telling the app to drop its own cached GPU
    resources.
  - Resize coalescing — a `Resized` delivered from a modal drag-resize loop is
    applied at the top of the next frame, never between surface acquire and
    present.

### Notes

- `winit` and `wgpu` types are part of this crate's public API, so their major
  versions are too: a `winit` 0.31 or `wgpu` 30 will be a breaking release here.
- The shell never calls `std::process::exit` and never prints; failures come
  back as `ShellError` and diagnostics go through the `log` facade.

### Migrating from a copied event loop

- Delete the app's own winit loop and call
  `run(ShellConfig::new("My App").with_logical_size(..), |init| Ok((app, NoHost)))`;
  the builder closure sees the real device scale and surface size
  (`init.size()`).
- What the shell does not own stays the app's, through `ShellHost` hooks
  (`on_frame`, a `paint` override, `after_paint`, `on_idle`,
  `on_geometry_changed`, `on_gpu_rebuilt`, `on_exit`): menus, file dialogs,
  crash reporting, single-instance, splash screens, async runtimes. An app
  that caches GPU resources drops them in `on_gpu_rebuilt`.
- Take `wgpu` and `winit` through this crate's re-exports, so their major
  versions always match the shell's.
- `demo-native` in the agg-gui repo is a complete port: a short `main.rs`
  and a `DemoHost`.
