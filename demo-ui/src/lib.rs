//! Shared demo UI — identical widget tree for both native and WASM targets.

mod api;
mod app_builder;
#[cfg(test)]
mod app_builder_tests;
mod backend_panel;
mod content;
mod font_init;
mod font_picker;
mod rendering_test;
mod runaway_detector;
mod screen_codec;
mod screen_share;
mod shell;
mod sidebar;
mod specs;
mod state;
mod top_bar;
mod url;
mod windows;

pub use api::{DemoHandles, PlatformHooks, PlatformKind};
pub use app_builder::build_demo_ui;
pub use backend_panel::{FrameHistory, RunMode};
pub use runaway_detector::{RunawayDetector, DEFAULT_RUNAWAY_THRESHOLD};
pub use screen_codec::{FrameDecoder, FrameEncoder};
pub use screen_share::{
    NullScreenTransport, QueuedScreenTransport, ScreenFrame, ScreenShareHandles,
    ScreenShareTransport,
};
pub use state::{SavedState, StateAccessor, WindowState};
pub use windows::{
    font_asset_by_name, install_font_bytes, load_font_by_name, take_pending_font_request,
    window_resize_sub_windows, FontAsset, ResizeTestWindow, DEFAULT_FONT_NAME, EMOJI_FONT_PATH,
    FONT_AWESOME_PATH,
};

/// Encode a top-down RGBA8 buffer as a PNG.
pub fn encode_png_rgba(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    agg_gui::screenshot::encode_png_rgba(rgba, width, height).unwrap_or_else(|e| {
        eprintln!("encode_png_rgba failed: {e}");
        Vec::new()
    })
}

/// The same ready-to-edit sample in the gallery and in headless projects.
pub fn svg_editor_demo(font: std::sync::Arc<agg_gui::Font>) -> Box<dyn agg_gui::Widget> {
    let editor = agg_gui::svg_editor::SvgEditor::new(font);
    editor
        .load("M12 10H88V60L50 92L12 60Z M32 32H68V55Q50 72 32 55Z")
        .expect("built-in house icon");
    Box::new(editor)
}
