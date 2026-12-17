//! A window whose device is lost recovers, on the machine's hardware
//! adapter: first lost between frames (no frame in flight), then in the
//! middle of a frame (surface texture acquired, frame submitted, not yet
//! presented). After each loss the shell rebuilds the GPU once
//! (`ShellLoop::recover_lost_device`, dropping the old `agg_gui_wgpu::Gpu`
//! and its surface) and goes on presenting frames. The window is also
//! resized after the warm-up and after the rebuilds, with no rebuild: the
//! `Gpu` holds the last frame's texture across that reconfigure (on Vulkan,
//! where it keeps it to destroy it before the surface is released).
//! Warnings and errors of every crate are printed to stderr. The scenario is in
//! `support/lost_device.rs`;
//! `lost_device_mid_frame_software_tests.rs` runs it on the software
//! adapter.
//!
//! A `harness = false` binary: winit wants its event loop on the main thread
//! (macOS) and allows one per process. Where no window or GPU can come up, or
//! the desktop stops showing the window for too long in the middle of the
//! test (another window over it, a locked screen), it says why and passes.

#[path = "support/lost_device.rs"]
mod lost_device;

use std::process::ExitCode;

fn main() -> ExitCode {
    lost_device::install_log_sink();
    lost_device::report(
        "a_device_lost_in_the_middle_of_a_frame_is_rebuilt_on_the_hardware_adapter",
        lost_device::lost_device_mid_frame("lost_device_mid_frame_tests", false),
    )
}
