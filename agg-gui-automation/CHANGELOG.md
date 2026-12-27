# Changelog

All notable changes to `agg-gui-automation` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [Unreleased]

### Changed

- `HeadlessWindow::handle` prefers a visible widget when several have the name: agg-gui's `TabView`
  keeps the pages not on show in the tree now.
- For the same reason `find_by_name` and `find_named_hits` can also return widgets on a `TabView`'s
  pages that are not on show.

## [0.2.0] - 2026-12-08

The crate is for tests and debug-only hosts now, not tests alone: an application can run itself
headless for an outside agent (behind a debug-only feature) on the pieces below. Every change is
additive, but a new `FileDialogKind` variant breaks an exhaustive `match` on it, hence 0.2.0.

### Added

- `HeadlessParker`, `HeadlessWaker` and `HostWakerGuard` (`driver/headless_loop.rs`): the idle
  wait of a long-running headless loop on `ClockPolicy::Real`. `park_until(deadline)` sleeps until
  the deadline or a wake from any thread (a wake that comes while the loop is busy is kept for the
  next park); `install_host_waker` points agg-gui's host waker at the parker, so a worker's
  redraw request or `ui_thread` post wakes it, until the guard drops.
- `HeadlessDriver::next_wake_at`: the earlier of the app's next scheduled draw and the thread's
  next queued `ui_thread` work.
- `HeadlessDriver::idle_wait` and `IdleWait`: what such a loop does after a frame. `PumpNow`
  while the app wants a draw or queued work is due; otherwise `ParkUntil(next_wake_at)`, capped at
  one frame interval while the background-busy hook reports work, so a loop waiting on a worker
  sleeps instead of spinning (`is_idle` is false the whole time the hook reports busy).
- `FileDialogKind::SelectFolder`: `AutomationFileDialog` as a folder pick. It closes only on an
  existing directory (one path, quotes trimmed) and otherwise stays open, saying why on a line
  named `AUTOMATION_DIALOG_ERROR`; `folder_from_text` is its check.
- `key_mapping` is public, with `chord_from_name` (`"ctrl+shift+s"`, `"ctrl+="`, `"ctrl+plus"`,
  `"enter"`, `"f5"`, any printable ASCII character, ... into
  the `Key` and `Modifiers` a real press gives through agg-gui's winit adapter), `chord_events`
  and `char_events` (the `ForwarderEvent`s agg-gui-shell sends for that press or typed
  character).

### Changed

- `paint_geometry` re-exports agg-gui's `widget::paint_geometry` (agg-gui 0.6.1), where the
  replay of painting's transform and clip chain now lives, so agg-gui's
  `find_widget_visible_rect` and this crate's lookups follow the same rules. Its items and their
  behaviour are unchanged.

## [0.1.1] - 2026-11-01

### Changed

- On the virtual clock, a condition wait (`wait_until`, `wait_for`, `assert`, `wait_for_name`,
  `wait_for_name_with`, `wait_for_widget_disappear`, `wait_for_widget_enabled`, `wait_for_image`,
  the image gestures' search, and `wait_for_idle`, whose condition is idle) sleeps one frame
  interval (10 ms) of real time before each frame it pumps while its condition is false and the
  background-busy hook reports busy, so it can no longer give up before the worker thread it waits
  on delivers, and a long `wait_for_idle` no longer races its virtual clock through its whole
  budget (firing hover, tooltip and double-click timers) while a worker runs. A wait whose
  condition already holds, or that runs with no background work, sleeps nothing; one whose
  condition comes true between two looks has paced the frames up to that look (about 50 ms for the
  name waits). `delay`, `wait_for_pending_ui_work`, the gestures' pauses and
  `HeadlessDriver::pump` keep taking no real time: they measure UI time, not the arrival of a
  result.
