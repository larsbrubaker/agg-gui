//! Browser test of the shell's device-loss rebuild, through the public
//! `start`: a page whose WebGPU device is destroyed under it (as a browser
//! may report a device it gave up on) rebuilds its GPU, tells the host, and
//! paints again, without a fatal report and without the app being rebuilt.
//!
//! A device the browser reports destroyed (`GPUDeviceLostReason`
//! "destroyed") is as unusable as one lost for any other reason, and the
//! shell never destroys its own device, so every loss rebuilds.
//!
//! wasm32 only, and in its own test binary: `start` claims the page once.
//! Run as the crate's library browser tests are (`src/web/frame_wasm_tests.rs`'s
//! header): `cargo test --target wasm32-unknown-unknown -p agg-gui-web-shell
//! --test device_destroyed` with the test runner and a matching chromedriver.
//!
//! Needs a browser with WebGPU. Headless Chrome has none unless it is started
//! with `--headless=new --enable-unsafe-webgpu`, passed through a capabilities
//! file named by `WASM_BINDGEN_TEST_WEBDRIVER_JSON`; without them `start`
//! reports `WebGpuUnavailable` and the test fails waiting for its first frame,
//! which is the browser's setup, not a shell bug. The recipe it passes with:
//! Chrome for Testing 156, chromedriver 156 and wasm-bindgen-test-runner
//! 0.2.130 (matching the lockfile's wasm-bindgen), with
//!
//! ```text
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=<path>/wasm-bindgen-test-runner
//! CHROMEDRIVER=<path>/chromedriver
//! WASM_BINDGEN_TEST_WEBDRIVER_JSON=<path>/webdriver.json
//! ```
//!
//! and `webdriver.json` holding
//!
//! ```text
//! {"goog:chromeOptions":{"binary":"<path to Chrome for Testing 156>",
//!   "args":["--headless=new","--enable-unsafe-webgpu"]}}
//! ```

#![cfg(target_arch = "wasm32")]

use std::cell::{Cell, RefCell};

use agg_gui_web_shell::agg_gui::{App, Container};
use agg_gui_web_shell::wgpu;
use agg_gui_web_shell::{
    start, Backend, Frame, GpuInfo, RedrawPolicy, WebShellConfig, WebShellHost,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

thread_local! {
    static DEVICE: RefCell<Option<std::sync::Arc<wgpu::Device>>> = const { RefCell::new(None) };
    static PRESENTS: Cell<u32> = const { Cell::new(0) };
    static REBUILDS: Cell<u32> = const { Cell::new(0) };
    static BUILDS: Cell<u32> = const { Cell::new(0) };
    static FATALS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Counts presented frames and rebuilds, and keeps the rebuilt device.
struct Recorder;

impl WebShellHost for Recorder {
    fn after_present(&mut self, _app: &mut App, _frame: &Frame) {
        PRESENTS.with(|p| p.set(p.get() + 1));
    }

    fn on_gpu_rebuilt(&mut self, _app: &mut App, gpu: &GpuInfo) {
        REBUILDS.with(|r| r.set(r.get() + 1));
        DEVICE.with(|d| *d.borrow_mut() = Some(std::sync::Arc::clone(&gpu.device)));
    }
}

/// Resolves after `ms` milliseconds.
async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .expect("window")
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .expect("setTimeout");
    });
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .expect("timer");
}

/// Waits up to `ms` for `done`, checking every 20 ms.
async fn wait_for(ms: i32, done: impl Fn() -> bool) -> bool {
    let mut waited = 0;
    while !done() {
        if waited >= ms {
            return false;
        }
        sleep(20).await;
        waited += 20;
    }
    true
}

fn presents() -> u32 {
    PRESENTS.with(|p| p.get())
}

#[wasm_bindgen_test]
async fn a_destroyed_device_is_rebuilt_and_the_page_paints_again() {
    let document = web_sys::window().expect("window").document().expect("doc");
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .expect("canvas")
        .dyn_into()
        .expect("is a canvas");
    canvas.set_id("device-destroyed-canvas");
    canvas
        .set_attribute("style", "width:64px;height:64px")
        .expect("style");
    document
        .body()
        .expect("body")
        .append_child(&canvas)
        .expect("append");

    let config = WebShellConfig::new("device-destroyed-canvas")
        .with_backend(Backend::WebGpu)
        // Painting every frame, so the test sees frames after the rebuild.
        .with_redraw_policy(RedrawPolicy::Continuous)
        .with_fatal_panel(false)
        .with_on_fatal(|e| FATALS.with(|f| f.borrow_mut().push(e.to_string())));
    start(config, |init| {
        BUILDS.with(|b| b.set(b.get() + 1));
        DEVICE.with(|d| *d.borrow_mut() = Some(std::sync::Arc::clone(&init.gpu().device)));
        Ok((App::new(Box::new(Container::new())), Recorder))
    })
    .expect("the shell starts");

    assert!(
        wait_for(5000, || presents() > 0).await,
        "the first frame presented; fatal reports: {:?}",
        FATALS.with(|f| f.borrow().clone())
    );

    let device = DEVICE
        .with(|d| d.borrow().clone())
        .expect("the builder saw the device");
    device.destroy();
    drop(device);

    assert!(
        wait_for(5000, || REBUILDS.with(|r| r.get()) == 1).await,
        "a destroyed device is rebuilt; fatal reports: {:?}",
        FATALS.with(|f| f.borrow().clone())
    );
    let after_rebuild = presents();
    assert!(
        wait_for(5000, || presents() > after_rebuild).await,
        "the rebuilt device paints"
    );
    assert_eq!(BUILDS.with(|b| b.get()), 1, "the app is kept, not rebuilt");
    assert!(
        FATALS.with(|f| f.borrow().is_empty()),
        "no fatal report: {:?}",
        FATALS.with(|f| f.borrow().clone())
    );
}
