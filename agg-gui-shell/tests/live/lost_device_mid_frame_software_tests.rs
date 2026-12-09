//! `lost_device_mid_frame_tests.rs` on wgpu's software adapter
//! (`ShellConfig::with_force_fallback_adapter`): WARP on DX12 on Windows,
//! lavapipe on Vulkan on Linux, so a machine whose hardware adapter is on
//! another backend still covers the swap chain of that one. Both losses
//! (between frames, then in the middle of a frame), the two resizes (which
//! show that DX12, where the `Gpu` keeps no frame's texture, reconfigures as
//! before) and the logged warnings and errors are as there; the scenario is
//! in `support/lost_device.rs`. It pins `ShellLoop::recover_lost_device`
//! releasing the `agg_gui_wgpu::Gpu` of the lost device, and the new one
//! configuring the same window.
//!
//! A `harness = false` binary: winit wants its event loop on the main thread
//! (macOS) and allows one per process. Where no window or software adapter
//! can come up (macOS has none) it says why and passes.

#[path = "support/lost_device.rs"]
mod lost_device;

use std::process::ExitCode;

fn main() -> ExitCode {
    lost_device::install_log_sink();
    lost_device::report(
        "a_device_lost_in_the_middle_of_a_frame_is_rebuilt_on_the_software_adapter",
        lost_device::lost_device_mid_frame("lost_device_mid_frame_software_tests", true),
    )
}
