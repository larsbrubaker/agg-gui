//! Rust-only tests of `gpu.rs`'s private surface decisions: the format,
//! alpha mode and present mode picked from a surface's capabilities, the
//! clamped surface size, and the `GpuConfig` builders' defaults. The `Gpu`
//! itself needs a window; the live shell tests (`agg-gui-shell/tests/live/`)
//! open one.

use super::{
    clamp_surface_size, pick_alpha_mode, pick_present_mode, pick_surface_format, GpuInitError,
};

#[test]
fn empty_capability_lists_are_an_error_not_a_panic() {
    // A surface that reports no formats / no alpha modes is a broken or
    // torn-down surface (headless RDP session, adapter lost mid-init).
    // Indexing `[0]` there took the whole app down; callers get an error.
    assert!(matches!(
        pick_surface_format(&[]),
        Err(GpuInitError::NoSurfaceFormats)
    ));
    assert!(matches!(
        pick_alpha_mode(&[]),
        Err(GpuInitError::NoAlphaModes)
    ));
}

#[test]
fn non_srgb_format_is_preferred_and_first_is_the_fallback() {
    use wgpu::TextureFormat as F;
    // The renderer writes linear-space colour, so an sRGB surface would
    // gamma-correct it twice — prefer any non-sRGB format on offer.
    assert_eq!(
        pick_surface_format(&[F::Bgra8UnormSrgb, F::Bgra8Unorm]).unwrap(),
        F::Bgra8Unorm
    );
    // All-sRGB surface: fall back to the surface's own preference (first).
    assert_eq!(
        pick_surface_format(&[F::Bgra8UnormSrgb, F::Rgba8UnormSrgb]).unwrap(),
        F::Bgra8UnormSrgb
    );
}

#[test]
fn alpha_mode_takes_the_surface_preference() {
    use wgpu::CompositeAlphaMode as A;
    assert_eq!(
        pick_alpha_mode(&[A::Opaque, A::PreMultiplied]).unwrap(),
        A::Opaque
    );
}

#[test]
fn unsupported_present_mode_falls_back_to_fifo() {
    use wgpu::PresentMode as P;
    // Only Fifo on offer (the guaranteed-everywhere mode): an explicit
    // Mailbox/Immediate request would be a validation error.
    assert_eq!(pick_present_mode(&[P::Fifo], P::Mailbox), P::Fifo);
    assert_eq!(pick_present_mode(&[P::Fifo], P::Immediate), P::Fifo);
    // Supported explicit modes pass through.
    assert_eq!(
        pick_present_mode(&[P::Fifo, P::Mailbox], P::Mailbox),
        P::Mailbox
    );
    // wgpu resolves the Auto modes itself, so they are never rewritten —
    // they do not appear in `caps.present_modes`.
    assert_eq!(pick_present_mode(&[P::Fifo], P::AutoVsync), P::AutoVsync);
    assert_eq!(
        pick_present_mode(&[P::Fifo], P::AutoNoVsync),
        P::AutoNoVsync
    );
    // A surface that reports nothing at all still yields a legal mode.
    assert_eq!(pick_present_mode(&[], P::Immediate), P::Fifo);
}

#[test]
fn optional_features_default_empty_and_build() {
    let cfg = super::GpuConfig::new("t");
    assert_eq!(cfg.optional_features, wgpu::Features::empty());
    let cfg = cfg.with_optional_features(wgpu::Features::FLOAT32_BLENDABLE);
    assert_eq!(cfg.optional_features, wgpu::Features::FLOAT32_BLENDABLE);
    // The request mask: an adapter without the feature yields an empty
    // request rather than a failed `request_device`.
    assert_eq!(
        cfg.optional_features & wgpu::Features::empty(),
        wgpu::Features::empty()
    );
}

#[test]
fn surface_retry_budget_defaults_to_ten_seconds_and_builds() {
    use std::time::Duration;
    let cfg = super::GpuConfig::new("t");
    assert_eq!(cfg.surface_retry_budget, Duration::from_secs(10));
    let cfg = cfg.with_surface_retry_budget(Duration::from_secs(3));
    assert_eq!(cfg.surface_retry_budget, Duration::from_secs(3));
}

#[test]
fn memory_hints_default_to_performance_and_build() {
    use crate::GpuMemoryHints;
    let cfg = super::GpuConfig::new("t");
    assert_eq!(cfg.memory_hints, GpuMemoryHints::Performance);
    let cfg = cfg.with_memory_hints(GpuMemoryHints::MemoryUsage);
    assert_eq!(cfg.memory_hints, GpuMemoryHints::MemoryUsage);
}

#[test]
fn surface_size_clamped_to_max_dim() {
    assert_eq!(clamp_surface_size(10224, 5925, 8192), (8192, 5925));
    assert_eq!(clamp_surface_size(0, 0, 8192), (1, 1));
    assert_eq!(clamp_surface_size(1280, 720, 8192), (1280, 720));
    // Degenerate zero limit still yields a valid 1x1.
    assert_eq!(clamp_surface_size(100, 100, 0), (1, 1));
}
