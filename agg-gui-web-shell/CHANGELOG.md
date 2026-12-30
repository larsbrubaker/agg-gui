# Changelog

All notable changes to this crate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [0.12.0] - 2026-12-30

### Added

- A refused motion permission is reported through `agg_gui::tilt::is_refused`.

### Changed

- Requires agg-gui 0.11 and agg-gui-wgpu 0.13.

### Fixed

- Tilt starts after one tap on iOS. Permission the page had already been given (asked for in a tap
  of its own) waited for another tap before readings came, and the shell's own prompt was tried as
  the finger came down, which iOS refuses; it now runs as the finger lifts, and a try the browser
  refused is repeated at the next tap.

## [0.11.0] - 2026-12-26

### Changed

- Requires agg-gui 0.10 and agg-gui-wgpu 0.12.

### Fixed

- A draw scheduled from `WebShellHost::on_frame` (`animation::request_draw_after`,
  `schedule_draw_after`) always gets its frame. One re-armed there while the last deadline was
  due, or that came due before the paint, was dropped, and the page slept until the next input.
- A nested microtask during a Firefox WebGL frame can no longer stop a
  healthy app during reload. Actual exceptions and traps still stop the
  frame loop and report the original error to the browser.

## [0.10.0] - 2026-12-12

### Changed

- **Breaking:** agg-gui-web-shell requires agg-gui 0.9.0 and agg-gui-wgpu 0.11.0 (it required
  0.8.0 and 0.10.0), the release that adds `claim_web_key_chord` and `claim_web_key` and whose
  `TextAreaScrollInfo::source_line_rows` became the query methods `first_row_of_line` /
  `line_count`. An app moves to agg-gui 0.9.0 with it; agg-gui's 0.9.0 entry has the migration.
- **Breaking:** `WebShellConfig` has two new public fields, `claimed_key_chords` and
  `claimed_keys` (see Added). Migration: a config built with a struct literal adds
  `claimed_key_chords: Vec::new()` and `claimed_keys: Vec::new()`.

### Added

- `WebShellConfig::with_claimed_key_chord(key)` and the `claimed_key_chords` field claim Ctrl/Cmd
  chords of named keys from the browser at start (`agg_gui::claim_web_key_chord`), such as
  `Key::PageDown` / `Key::PageUp` for an app that switches its own tabs with them. A config built
  with a struct literal needs the new field (`claimed_key_chords: Vec::new()`).
- `WebShellConfig::with_claimed_key(key)` and the `claimed_keys` field claim keys pressed without
  Ctrl/Cmd from the browser at start (`agg_gui::claim_web_key`), such as `Key::F(3)` for an app's
  own find next / previous (Shift+F3 included). A config built with a struct literal needs the new
  field (`claimed_keys: Vec::new()`).

## [0.9.0]

### Changed

- **Breaking:** agg-gui-web-shell requires agg-gui 0.8.0 and agg-gui-wgpu 0.10.0 (it required
  0.7.0 and 0.9.0), whose on-screen keyboard has a suggestion strip and whose `TextInputHints` has
  a new `autocorrect` field. An app moves to agg-gui 0.8.0 with it.

## [0.8.2]

### Fixed

- A WebGPU device the browser reports destroyed (`GPUDeviceLostReason` "destroyed") is now
  rebuilt like any other lost device: the host gets `WebShellHost::on_gpu_rebuilt`, the app is
  kept, and the page paints again. Before, a destroyed device stayed installed and every later
  frame painted into nothing. The shell never destroys its own device, so every loss it hears of
  happened under the page.

### Known limitation

- A browser that throws from a GPU call before its device-lost promise has resolved (Safari's
  `GPUDevice.createTexture: Unable to create texture`, seen once its GPU process is gone) still
  stops the app. wgpu's WebGPU backend unwraps every such call, so the frame panics; the shell
  reports it once as `WebShellError::FrameFailed` and stops, and the user is asked to reload.

## [0.8.1]

### Fixed

- A frame cut short by an error (a JavaScript exception thrown by a browser call, or a WebAssembly
  trap such as running out of memory) now stops the app cleanly: the shell reports it once through
  the fatal path as the new `WebShellError::FrameFailed` (the console, the app's `on_fatal` hook,
  and the panel, which reads "… stopped: …" and asks the user to reload the page), then stops
  ticking and stops touching the GPU. Before, the frame left the shell's GPU state borrowed for good,
  and the next GPU completion panicked with "RefCell already mutably borrowed", a second error that
  hid the first (seen on Chrome's WebGPU, from the check of how late the browser reports finished
  frames).
- GPU completions and that check borrow nothing they cannot get, so a completion arriving while a
  frame holds the GPU state (wgpu's WebGL2 backend runs them inside `queue.submit`) can never panic.
- After a failed frame the shell's DOM listeners (pointer, wheel, touch, keys, IME, file drop,
  resize, device tilt) do nothing, and keys stay with the page, so a pointer move over a canvas the
  app left on screen (with the fatal panel turned off) no longer panics on the cursor the failed
  frame held. The page-hide flush still runs (`WebShellHost::on_page_hide`, skipped while the app
  or host is borrowed), so a host's settings survive the reload.

## [0.8.0]

### Changed

- **Breaking:** agg-gui-web-shell requires agg-gui 0.7.0 and agg-gui-wgpu 0.9.0 (it required 0.6.0
  and 0.8.0), whose on-screen keyboard rises only after a finger's or a pen's press. An app moves
  to agg-gui 0.7.0 with it.
- A stylus's press (`pointerType` `"pen"`: an Apple Pencil, an S Pen) is forwarded as
  `ForwarderEvent::PenDown`: it still presses, drags and releases as a mouse does, and a text field
  it focuses raises the on-screen keyboard.
- A touchscreen Windows, Linux or ChromeOS desktop runs with the desktop input profile (agg-gui
  0.7.0's `input_profile_from_hint`), and agg-gui's on-screen keyboard is on wherever the screen
  takes touch (`navigator.maxTouchPoints` above 0), rising only for a finger or a pen. The
  `?agg_input=mobile` switch forces a mobile profile (`MobileOther` on a desktop system).

## [0.7.0]

### Changed

- **Breaking:** agg-gui-web-shell requires agg-gui 0.6.0 and agg-gui-wgpu 0.8.0 (it required 0.5.21
  and 0.7.3), which build on agg-rust 2.0.0. An app moves to agg-gui 0.6.0 with it, and to
  agg-rust 2.0.0 if it depends on agg-rust itself.

## [0.6.5] - 2026-11-22

The first release on crates.io since 0.6.1: it also carries 0.6.2 to 0.6.4, which were not
published on their own.

### Added (0.6.5)

- The browser shell serves `agg_gui::frame_capture` on WebGPU and its WebGL2 fallback: an app can
  ask for the next frame (or a region of it) as RGBA pixels without turning on `offscreen_scene`.
  Only the asked-for frame renders offscreen and is blitted to the canvas; the frames after render
  straight into the canvas again. With `offscreen_scene` on, the capture reads its scene target.

### Changed (0.6.4)

- A frame lays the tree out when a widget in it asked to be drawn (`Widget::needs_draw`), as well
  as when its layout key changed or a layout was requested (agg-gui 0.5.17,
  `LayoutTracker::needs_layout_for`): a widget that steps an animation or a status in `layout`
  keeps moving now that a layout no longer asks for the next frame itself. Such a frame leaves the
  invalidation epoch alone.

### Added

- Queued work runs between frames: a task a promise woke (`agg_gui::frame_demand::notify_work`)
  runs in a work run posted on a `MessageChannel` soon after the wake, not at the next animation
  frame, so a load awaiting one promise after another no longer waits a display frame per await.
  A work run drains `agg_gui::ui_thread` and runs the app's between-frames pumps
  (`ui_thread::run_between_frames`), paints nothing, and ends with the same decision a tick ends
  with: what its work asked for is painted on the next frame, and an idle page still sleeps. A work
  wake inside a tick posts one run when the tick ends; one inside a work run posts none, so work
  that wakes itself never spins the page. Requires agg-gui 0.5.16 (0.6.3).

### Fixed

- A one-finger drag on a touchscreen stays a drag when the app's frames are slow (seconds-long
  frames in software rendering): each touch is delivered with when it happened (its DOM
  `timeStamp` on agg-gui's UI clock, through `InputForwarder::platform_at`), so a move made inside
  the long-press delay but handled after it no longer turns the drag into a long press (a right
  click). A touch move the browser coalesced is forwarded as each of its samples
  (`getCoalescedEvents()`), in order and with its own time, so a drag that crossed the slop early
  in a slow frame is not judged by the frame's last sample. Input held while the app was busy
  keeps its time. Requires agg-gui 0.5.15 (0.6.2).

## [0.6.1] - 2026-11-17

The crate's first release on crates.io.

### Fixed

- In Firefox, a WebGPU canvas no longer leaks GPU memory with every frame
  it presents. Firefox keeps one canvas-sized texture alive per frame shown
  on a `bgra8unorm` canvas until its GPU process exits, so an app that kept
  drawing (orbiting a 3D view, say) ran the graphics card out of memory
  within minutes, lost the device and hung the tab. Firefox's WebGPU
  canvases are now configured `rgba8unorm` instead, which does not leak.
  An app whose own pipelines are built for `GpuInfo::surface_format` needs
  no change; one that assumed `bgra8unorm` reads the format from there.
  Other browsers, WebGL2 canvases and the native shells keep `bgra8unorm`.
- In Firefox, an app on this shell no longer loses its WebGPU device with
  `Out of memory` after a minute or two of redraws: the crate now requires
  agg-gui-wgpu 0.7.1, which reuses its bind groups from frame to frame.
  Firefox frees a bind group only when JavaScript's garbage collector
  collects it, so 0.7.0's few hundred new ones per frame filled the D3D12
  descriptor heap.

## [0.6.0] - Not published; first on crates.io in 0.6.1

### Changed

- **Breaking:** built on agg-gui-wgpu 0.7.0, whose types this crate
  re-exports (the whole crate as `agg_gui_wgpu`, and `WgpuGfxCtx`),
  so their 0.6.0 and 0.7.0 changes reach this crate's API (0.7.0: the
  `SsaaFramebuffer` blits take the queue). A consumer that names
  agg-gui-wgpu itself moves it to 0.7 too; one that sets
  `default-features = false` on agg-gui-wgpu and renders through WebGL2
  enables its `webgl` feature.
- The tumble cube and every other custom render pass on agg-gui-wgpu rebuild
  their GPU state after this shell rebuilds a lost device (agg-gui-wgpu
  0.6.0), and the buffers agg-gui-wgpu lets go are destroyed rather than
  left to the browser's garbage collector.
- With `offscreen_scene`, the scene blit's per-draw buffers are destroyed
  right after its submit instead of waiting for the garbage collector.
- A frame painted on a lost device no longer panics in the SSAA blit (the
  `offscreen_scene` blit included) or the tumble cube (agg-gui-wgpu 0.7.0):
  the frame is lost and the shell rebuilds the device, as it already did.
- On WebGPU, the default device limits (no `WebShellConfig::limits`
  override) take the adapter's own `max_storage_buffer_binding_size` and
  `max_buffer_size` instead of wgpu's 128 MiB / 256 MiB defaults, as
  agg-gui-wgpu 0.6.1's native devices do, so a compute pass can use buffers
  as large as the browser allows. WebGL2's limits are unchanged.
- The device also gets `wgpu::Features::TIMESTAMP_QUERY` whenever the adapter
  offers it, whatever `WebShellConfig::optional_features` holds, as
  agg-gui-wgpu 0.6.1's devices do. A browser may round the timestamps
  (Chrome rounds them to 100 microseconds), so a short pass cannot be timed
  finely there.

### Added

- Idle sleep: the frame loop stops requesting animation frames while nothing
  needs one (no repaint, draw or layout request, animation, held pointer,
  connected gamepad, pending tilt or fullscreen request, or host poll), and
  arms one `setTimeout` for the earliest scheduled draw or queued idle work
  (`ui_thread::next_due`, asked directly so work posted mid-tick is never
  lost to the paint's flag clear) instead of ticking until it. Input,
  agg-gui requests made outside a tick (through the new
  `agg_gui::frame_demand` hook), a canvas `ResizeObserver`, DPR and
  fullscreen changes, `gamepadconnected`, visibility, device loss and a
  failed device rebuild (to arm its backoff timer) wake it; input held while
  the app was borrowed keeps it running until delivered. A withdrawn
  `agg_gui::animation::ScheduledDraw` re-arms the timer for the next
  deadline, or lets the loop sleep with none. Frame pacing is unchanged: a
  redraw waiting for the GPU keeps the loop running until it paints.
  `request_tick()` asks for one tick from an export; a host that polls in
  `on_tick` returns `true` from the new `WebShellHost::wants_tick`, which
  `demo-wgpu`'s deprecated `web_shell::start` wrapper does for its per-frame
  closure.
- The canvas's render context records its device's generation
  (`agg_gui_wgpu::next_device_generation`, taken anew for every device-loss
  rebuild), so custom render passes see
  `WgpuCustomRenderCtx::device_generation`. Frame completion times
  (`WgpuCustomRenderCtx::last_frame_completion`) come from the render context
  as on native.
- `WebShellConfig::with_adapter_check(|adapter| -> Result<(), String>)` /
  `adapter_check`: the app checks the adapter the browser handed out (downlevel
  flags, texture format features) before the device is requested, and on every
  device-loss rebuild. An `Err` stops start-up with the app's own message as the
  new `WebShellError::AdapterRejected`, through the fatal path (console,
  `on_fatal`, the panel). `GpuInfo::adapter` hands the adapter to the app
  builder and `on_gpu_rebuilt`, and the render context records it, so custom
  render passes see its downlevel capabilities.

- `WebShellConfig::with_claimed_shortcut(key)` / `claimed_shortcuts`: Ctrl/Cmd shortcuts the app
  handles itself and takes from the browser (`'s'` for Save, so "Save Page As" does not open),
  applied at start through agg-gui's `claim_web_shortcut`. Empty by default.

- `WebShellConfig::with_keyboard_needs_focus`: for a canvas embedded in a
  larger page, keys and the clipboard reach the app only while the canvas (or
  the shell's IME input) has focus, and a press on the canvas focuses it
  without scrolling the page (a canvas with no `tabindex` gets
  `tabindex="0"` so it can take focus). With focus elsewhere the page keeps its own
  keyboard scrolling, find and copy. Off by default (a full-window app owns
  every key). Built on agg-gui's new
  `web_adapter::install_keyboard_listeners_while`.

- The canvas surface format follows agg-gui-wgpu's `choose_surface_format`:
  Bgra8Unorm whichever of the two 8-bit orders the browser lists first, so a
  browser capture is the same pixels as a native window and a headless golden.

- Window activation: the page's `blur` / `focus` on `window` (a tab or app
  switch) reach the app as `App::on_window_deactivated` /
  `App::on_window_activated`; a drag in progress on blur ends with
  `Event::MouseCaptureLost`.

- File drag-and-drop on the canvas: `dragenter` / `dragover` of a drag that
  carries files are accepted (so the browser delivers the drop instead of
  opening the file) and sent as `App::on_file_drag_hover` with no paths;
  `dragleave` sends `App::on_file_drag_leave`; `drop` ends the hover at once,
  reads every file's bytes, and sends them together through
  `App::on_file_data_dropped` at the drop position.

- `Frame::needs_layout` honours `agg_gui::animation::request_layout()`: a
  pending request lays out the frame even when the layout key is unchanged.

- First release: the browser counterpart of `agg-gui-shell`, extracted from
  `demo-wgpu`'s `web_shell` and merged with AtomArtist's hand-rolled web shell.
- `start(WebShellConfig, builder)` — canvas lookup, client-platform detection
  (`?agg_input=mobile|desktop` override), async GPU bring-up, then the app
  builder (after the GPU exists, like the native shell), and the
  `requestAnimationFrame` loop.
- `Backend::{WebGpu, WebGl2, PreferWebGpu}` — the consumer picks the browser
  graphics API; `PreferWebGpu` probes WebGPU before the canvas is bound so the
  WebGL2 fallback is clean. WebGPU is behind the default `webgpu` feature.
- `WebShellHost` mirroring `agg_gui_shell::ShellHost` (`on_frame`, `paint`,
  `after_paint`, `on_geometry_changed`, `on_idle`, `on_gpu_rebuilt`) plus
  web-only `on_tick` (every rAF) and `on_page_hide` (visibilitychange/pagehide
  flush).
- `RedrawPolicy::{Reactive, Continuous}` with scheduled-deadline wake-ups, and
  `FirstPaintGate` — the first frame always paints, fixing the
  blank-page-until-resize bug AtomArtist hit.
- DOM pointer (mouse / pen / multi-touch), wheel, pointer-leave and
  context-menu forwarding; keyboard + clipboard via `agg_gui::web_adapter`;
  window-level pointer-release resync behind `WebShellControl::pointer_idle`.
- DPR tracking and canvas backing-store sizing every tick, clamped to the
  device texture limit; surface-acquire recovery; device-loss rebuild.
- `WebShellConfig::offscreen_scene` — render through a copyable scene texture
  so `WgpuGfxCtx::capture_screenshot` works on the web.
- `LocalStorageSettings` / `MemorySettings` / `SettingsAutoSave` — optional
  diff-guarded, pointer-idle-gated settings persistence.
- `agg_gui::fullscreen` (with mobile orientation lock), `agg_gui::tilt` and
  `agg_gui::gamepad` plumbing, and a fatal-error panel in place of the canvas.
- Fatal-error path shared by every failure (sync start errors included):
  `console.error`, `WebShellConfig::with_on_fatal` hook, and the panel, with
  `with_app_name` / `with_fatal_message` wording and a `prefers-color-scheme`
  dark style (or `with_fatal_panel_class` for page-owned CSS).
- `WebShellConfig::with_required_features` (`WebShellError::MissingFeatures`
  when the adapter lacks one).
- `WebShellHost::after_present` hook and wasm `has_presented()`.
- `WebShellError::AlreadyStarted` (a second `start` on the page) and
  `WebShellError::DeviceLost`.
- Re-exports of `agg_gui`, `agg_gui_wgpu` and (wasm) `web_sys`.

### Changed (relative to the first draft of this release)

- Internals are no longer public: `dom_math`, `FirstPaintGate`,
  `wants_paint`, `layout_key` / `LayoutKey`, `device_limits`,
  `pick_surface_format`. `Backend` and `RedrawPolicy` are `#[non_exhaustive]`.
- Mouse/pen moves no longer force a repaint; they paint through
  `App::wants_draw()` like the pre-extraction `demo-wgpu` shell.
- **Breaking for consumers that set `default-features = false`:** WebGL2 is
  the new `webgl` feature, on by default next to `webgpu` (forwarding to
  agg-gui-wgpu's `webgl`). A WebGL2-only app that turned default features off
  must now ask for it: `default-features = false, features = ["webgl"]`;
  without it `Backend::WebGl2` fails with `BackendNotCompiled`. A WebGPU-only
  app builds with
  `default-features = false, features = ["webgpu"]` and leaves wgpu's GLES
  backend and GLSL shader writer (about 2.4 MB) out of its wasm.
  `Backend::wgpu_backends` returns only what is compiled in, so asking for
  WebGL2 without the feature is `WebShellError::BackendNotCompiled`.

### Fixed

- A canvas embedded in a page that scrolls keeps its gestures from the page:
  a middle press on it no longer starts the browser's autoscroll (Windows)
  and a middle click no longer pastes (Linux) while the app pans with the
  button, since its `mousedown`, `mouseup` and `auxclick` have their browser
  handling cancelled (the pointer events still reach the app). The wheel and
  `contextmenu` listeners are registered `passive: false`, so their
  cancelling is honoured on every browser.
- A full-window app on a page that sizes its canvas with `100vh` no longer
  runs under the bottom of the screen on Android Chrome while the address bar
  shows (`100vh` there is the viewport with the bar hidden, about 56 CSS px
  taller), which cut off the on-screen keyboard's bottom row. Each tick the
  shell caps the canvas's inline `max-height` at the visible viewport's
  bottom (`innerHeight` less the canvas's top), so the CSS box, the backing
  store and the app's logical height are what shows; the bar showing or
  hiding fires `resize`, and the next tick moves the cap. A canvas laid out
  to fit is unaffected, the page's scrolling is left alone, and an embedded
  canvas (`keyboard_needs_focus`) is never capped. Host pages should still
  use `100dvh` (with a `100vh` fallback) so the page itself fits.
- A slow GPU no longer builds a backlog of frames: the frame loop counts each
  presented frame until its `onSubmittedWorkDone()` resolves and keeps at
  most two on the GPU, one while the device's recent frames take longer than
  50 ms. While the GPU is full it skips painting and keeps the redraw
  pending, so the first tick after the GPU catches up paints the latest
  state. Ticks, `on_tick` and input run at the display rate throughout. On
  SwiftShader at device scale 3, dragging the camera of a 3D view had the
  browser's animation frames slow to about 2 a second without a limit and
  under 5 with two in flight; with one they stay at 60 (309 mouse moves
  handled in 8 s against 16). A real GPU (Metal) paints 57-60 frames a second
  with any limit. A frame whose completion is overdue (four times the
  slowest recent frame, between 1 and 10 s) stops being waited for, with one
  console warning per stall, and teaches the wait, so a GPU slower than a
  second a frame is treated as slow rather than stalled from its second
  frame on. Each frame's time is its own time on the GPU (from when the frame
  ahead of it finished), and a slow device goes back to two in flight only
  below 35 ms, so the limit does not switch every frame. The count and the
  learned frame times start again whenever a device is installed, so a lost
  or wedged GPU cannot stop painting for good.
- Firefox paints every frame of an animation again instead of about ten a
  second. Firefox's WebGPU reports a finished frame when it next presents one
  or at its own 100 ms device poll, so a lone frame (the last before a pause)
  was reported up to 100 ms late, timed as a slow GPU, and the gate dropped
  to one frame in flight; with nothing presented behind it, every frame then
  waited for the poll. A lone frame slower than 50 ms now holds painting and
  asks the browser an empty `onSubmittedWorkDone` (no submit); two answered
  late in a row show the delay is the browser's, and from then on lone frames
  are not timed and two frames stay in flight. A prompt answer means the
  frame really was slow, and it is learned as before. Measured on an M4 Max
  with MatterCAD's editor sliding in: Firefox 157 painted 6 frames in the
  half-second slide before and 24 after, the same as Chrome. Only the
  browser's WebGPU is asked; wgpu's WebGL2 backend is unchanged.
- Resizing the window or the devtools panel in Firefox no longer shows a
  black canvas for several frames in a row instead of the last picture.
  Setting a canvas's size clears it, and the shell resized on every tick,
  even on one that could not paint because the GPU still held the frames
  allowed in flight (in Firefox, which reports finished frames late, most
  resize ticks). The backing store now takes a new size only on a tick that
  paints: while the GPU is busy the canvas keeps its size and scale, and the
  host's geometry and the paint stay with it, so the browser stretches the
  last frame; the first tick that can paint applies the size and paints it.
  Without a GPU that can paint (init, a rebuild, a lost device) the size
  applies at once, as before.
- Every frame starts from the theme's background: an area no widget paints
  shows the background, never the canvas's initial transparent black or an
  earlier frame's drawing.
- Canvas resized every frame when `client × DPR` exceeded the GPU's
  `max_texture_dimension_2d`: the backing store is now fitted once (scale
  reduced uniformly) and pointer mapping uses the fitted scale.
- A failing device-loss rebuild retried every frame; it now backs off
  exponentially and shows the fatal panel after 5 attempts. A lost WebGL2
  context is reported instead of leaving a dead canvas.
- `WebShellControl::pointer_idle` was true during touch drags; touch contacts
  are now counted.
- `on_geometry_changed` never delivered the boot geometry; it now fires once
  right after the app is built.
- A global `set_redraw_policy` called inside `on_idle` was overwritten.
- `start` errors detected synchronously (canvas not found) were silent unless
  the caller logged them; they now take the fatal path too.
- Frames are presented through `WgpuGfxCtx::present`, which releases the
  context's stashed back-buffer handle before presenting (the DX12 resize
  crash fixed in agg-gui-wgpu 0.5.3, the minimum version this crate requires).
