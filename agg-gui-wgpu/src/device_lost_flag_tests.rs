//! Rust-only tests of `device_lost_flag.rs`: a lost device means no read of
//! a mapped buffer, every clone of a flag sees the loss, and a simulated loss
//! raises the flag and invalidates the device at once, with no poll.

use super::*;

#[test]
fn a_device_nobody_watches_allows_the_read() {
    assert_eq!(mapped_read_allowed(None), Ok(()));
}

#[test]
fn a_live_device_allows_the_read() {
    let flag = DeviceLostFlag::default();
    assert_eq!(mapped_read_allowed(Some(flag.loss())), Ok(()));
}

#[test]
fn a_lost_device_refuses_the_read_with_its_reason() {
    let flag = DeviceLostFlag::default();
    flag.record_for_test("Unknown: the driver reset");
    assert_eq!(
        mapped_read_allowed(Some(flag.loss())),
        Err("Unknown: the driver reset".to_owned())
    );
}

#[test]
fn every_clone_sees_a_loss_recorded_after_it_was_made() {
    let flag = DeviceLostFlag::default();
    let kept = flag.clone();
    assert!(!kept.is_lost());
    assert_eq!(kept.lost_reason(), None);
    flag.record_for_test("Destroyed");
    assert!(kept.is_lost());
    assert_eq!(kept.lost_reason().as_deref(), Some("Destroyed"));
}

#[test]
fn a_simulated_loss_raises_the_flag_and_kills_the_device_without_a_poll() {
    // A device of the test's own: the shared one must outlive this test.
    let Ok(gpu) = crate::HeadlessGpu::create() else {
        eprintln!("SKIP: no GPU adapter");
        return;
    };
    let device = gpu.device();
    let flag = gpu.device_lost_flag();
    assert!(!flag.is_lost(), "a fresh device is not lost");

    flag.simulate_loss(device);
    assert!(flag.is_lost(), "the flag is raised with no poll");
    assert!(flag.lost_reason().is_some(), "a lost device has a reason");

    // A buffer made after the loss is invalid: mapping it fails at once.
    // The scope keeps the validation error off the (absent) uncaptured-error
    // handler, whose default panics.
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("after simulated loss"),
        size: 16,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mapped = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&mapped);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            *seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.is_ok());
        });
    let _ = pollster::block_on(scope.pop());
    assert_eq!(
        *mapped.lock().unwrap_or_else(|e| e.into_inner()),
        Some(false),
        "mapping a buffer of a lost device fails at once"
    );
}
