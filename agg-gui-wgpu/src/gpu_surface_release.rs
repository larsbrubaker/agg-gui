//! What wgpu 29's backends need from this crate before a window's surface
//! may be released, so that a lost device's [`Gpu`] can be dropped, and a
//! new one made for the same window, without a panic or a refused swap
//! chain.
//!
//! Pulled in via `#[path]` as the `surface_release` child module of
//! `gpu.rs`, which owns the one `Gpu` field ([`FrameInFlight`]) and the one
//! method ([`Gpu::release_for_rebuild`]) these rules need.
//!
//! **Vulkan: the frame last acquired is destroyed first.** wgpu-core's
//! `Surface::present` and `Surface::discard` check the device's validity
//! before they take the acquired texture back, so after a device loss in the
//! middle of a frame (acquired, not yet presented) both return early and
//! wgpu-core keeps the texture; so does a `wgpu::SurfaceTexture` dropped
//! while a panic unwinds, which skips its discard. The Vulkan hal's surface
//! texture holds the swap chain's acquire semaphore, and releasing the
//! surface (`unconfigure` -> `release_resources`) expects to own every
//! semaphore again and panics otherwise ("Trying to destroy a
//! SwapchainAcquireSemaphore that is still in use by a SurfaceTexture"),
//! inside a destructor while unwinding, which aborts the process.
//! [`FrameInFlight`] keeps a handle to the texture of the frame last
//! acquired and destroys it before the surface goes: wgpu-core's
//! `Texture::destroy` takes the hal surface texture out of a surface
//! texture and drops it, with no check of the device's validity, which
//! hands the semaphore back. wgpu 31's `Surface` teardown does the same
//! itself.
//!
//! **DX12: the lost device is drained first.** Each surface texture is a
//! wgpu-core texture whose clear view holds a reference to the swap chain's
//! back buffer, and after a present wgpu-core keeps that texture until the
//! next `maintain` triages the finished submission (the next frame's
//! submit, or a poll). A lost device gets neither, so the back buffers stay
//! referenced past the old surface's release and DXGI refuses the new
//! surface's swap chain for the same window (`CreateSwapChainForHwnd`:
//! `0x80070005`, access denied). wgpu-core waits for the device before every
//! `Surface::configure` for the same reason. [`drain_before_release`] polls
//! the dead device once, bounded, so it triages and drops them.
//!
//! Tests: `gpu_surface_release_tests.rs` (the guard on a headless device),
//! and the live shell tests in `agg-gui-shell/tests/live/` (a real window
//! losing its device between frames and in the middle of a frame, and a
//! panic in the middle of a frame).
//!
//! [`Gpu`]: super::Gpu
//! [`Gpu::release_for_rebuild`]: super::Gpu::release_for_rebuild

use std::sync::{Mutex, PoisonError};

/// The surface texture of the frame a [`super::Gpu`] last handed out, kept
/// so it can be destroyed before the surface is released (see the module
/// docs). Declared before the surface in `Gpu`, so it drops first.
pub(super) struct FrameInFlight {
    /// Whether this backend needs the guard at all.
    tracks: bool,
    /// A `Mutex` because acquisition takes `&Gpu` and `Gpu` must stay
    /// `Send + Sync`; it is never contended.
    texture: Mutex<Option<wgpu::Texture>>,
}

impl FrameInFlight {
    /// A guard for a surface on `backend`. Only Vulkan tracks: only its hal
    /// ties a per-frame object (the swap chain's acquire and present
    /// semaphores) to the surface texture and panics when one is still
    /// referenced at release. On DX12 a handle to a presented frame's texture
    /// kept past `present` keeps the back buffer referenced and breaks the
    /// next resize (see `WgpuGfxCtx::present` in `screenshot_readback.rs`),
    /// so nothing is kept there; Metal and GL need nothing.
    pub(super) fn for_backend(backend: wgpu::Backend) -> Self {
        Self {
            tracks: backend == wgpu::Backend::Vulkan,
            texture: Mutex::new(None),
        }
    }

    /// Remember `texture` as the frame in flight. The previous handle is
    /// dropped without being destroyed: a successful acquire proves the
    /// previous frame was presented or discarded.
    pub(super) fn hold(&self, texture: &wgpu::Texture) {
        if self.tracks {
            let previous = self
                .texture
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .replace(texture.clone());
            drop(previous);
        }
    }
}

impl Drop for FrameInFlight {
    /// Destroy the frame last acquired. On a frame that was presented or
    /// discarded wgpu-core finds nothing to take and returns; on one still
    /// acquired it drops the hal surface texture, releasing the swap chain's
    /// semaphore. `Texture::destroy` does not panic on a lost device, so it
    /// needs no containment.
    fn drop(&mut self) {
        let held = self
            .texture
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(texture) = held {
            texture.destroy();
        }
    }
}

/// Before a lost device's surface is released for a rebuild: on DX12 only,
/// wait (bounded, [`crate::GPU_TEARDOWN_BUDGET`]) for the dead device to
/// finish and triage what it was given, so the back buffers its finished
/// frames still reference are dropped (see the module docs). The release
/// goes on whatever this returns; a failure is logged.
///
/// No loss record is handed to the wait on purpose: the device is known
/// lost, and the wait would otherwise return without polling. A panic inside
/// the poll is caught there (`crate::gpu_wait::catch_poll`). DX12 only: on
/// Vulkan and Metal wgpu 29's poll of a driver-lost device panics (see
/// `gpu_wait.rs`), and neither needs it (Vulkan destroys its swap chain
/// explicitly, a `CAMetalLayer` is not exclusive to one swap chain); on DX12
/// the fence of a removed device reads as complete (`GetCompletedValue`
/// returns `u64::MAX`), so the poll returns.
pub(super) fn drain_before_release(device: &wgpu::Device, backend: wgpu::Backend) {
    if backend != wgpu::Backend::Dx12 {
        return;
    }
    let drained = crate::gpu_wait::wait_for_submission(
        device,
        None,
        None,
        crate::gpu_budget::GPU_TEARDOWN_BUDGET,
    );
    if let Err(error) = drained {
        log::warn!(
            "agg-gui-wgpu: draining the lost device before releasing its surface failed \
             ({error}); the rebuilt device may be refused the window's swap chain"
        );
    }
}

#[cfg(test)]
#[path = "gpu_surface_release_tests.rs"]
mod tests;
