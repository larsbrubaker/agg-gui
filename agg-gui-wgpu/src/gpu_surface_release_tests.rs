//! Rust-only tests of `gpu_surface_release.rs`'s [`FrameInFlight`] guard,
//! without a window: on a headless device with ordinary textures standing in
//! for surface textures, a tracking guard destroys the texture it holds when
//! it drops, and only that one; a guard for a backend that does not track
//! holds and destroys nothing. Whether a texture was destroyed is read from
//! wgpu: a `Queue::write_texture` into a destroyed texture is a validation
//! error naming it destroyed.
//!
//! What the guard is for on a real surface is covered by the live shell
//! tests (`agg-gui-shell/tests/live/`). Skipped (passes trivially) when no
//! GPU adapter is available.

use super::FrameInFlight;
use crate::HeadlessGpu;

fn texture(gpu: &HeadlessGpu, label: &str) -> wgpu::Texture {
    gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// The validation error a write into `texture` raises, if any.
fn write_error(gpu: &HeadlessGpu, texture: &wgpu::Texture) -> Option<String> {
    let scope = gpu.device().push_error_scope(wgpu::ErrorFilter::Validation);
    gpu.queue().write_texture(
        texture.as_image_copy(),
        &[0u8; 4 * 4 * 4],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * 4),
            rows_per_image: Some(4),
        },
        texture.size(),
    );
    pollster::block_on(scope.pop()).map(|error| error.to_string())
}

fn is_destroyed(gpu: &HeadlessGpu, texture: &wgpu::Texture) -> bool {
    match write_error(gpu, texture) {
        None => false,
        Some(error) => {
            assert!(
                error.to_lowercase().contains("destroyed"),
                "the write failed for another reason: {error}"
            );
            true
        }
    }
}

#[test]
fn a_tracking_guard_destroys_the_texture_it_holds_when_it_drops() {
    let Ok(gpu) = HeadlessGpu::shared() else {
        eprintln!("SKIP: no GPU adapter");
        return;
    };
    let frame = texture(gpu, "frame in flight");
    let guard = FrameInFlight::for_backend(wgpu::Backend::Vulkan);
    guard.hold(&frame);
    assert!(!is_destroyed(gpu, &frame), "holding does not destroy");
    drop(guard);
    assert!(is_destroyed(gpu, &frame), "dropping the guard destroys it");
}

#[test]
fn holding_a_new_frame_does_not_destroy_the_previous_one() {
    let Ok(gpu) = HeadlessGpu::shared() else {
        eprintln!("SKIP: no GPU adapter");
        return;
    };
    let presented = texture(gpu, "presented frame");
    let next = texture(gpu, "next frame");
    let guard = FrameInFlight::for_backend(wgpu::Backend::Vulkan);
    guard.hold(&presented);
    guard.hold(&next);
    drop(guard);
    assert!(
        !is_destroyed(gpu, &presented),
        "a frame replaced by a later acquire is left alone"
    );
    assert!(is_destroyed(gpu, &next), "the frame last held is destroyed");
}

#[test]
fn a_guard_for_a_backend_that_does_not_track_destroys_nothing() {
    let Ok(gpu) = HeadlessGpu::shared() else {
        eprintln!("SKIP: no GPU adapter");
        return;
    };
    let frame = texture(gpu, "dx12 frame");
    let guard = FrameInFlight::for_backend(wgpu::Backend::Dx12);
    guard.hold(&frame);
    assert!(
        guard
            .texture
            .lock()
            .map(|held| held.is_none())
            .unwrap_or(false),
        "nothing is kept on a backend that does not track"
    );
    drop(guard);
    assert!(!is_destroyed(gpu, &frame), "nothing is destroyed");
}
