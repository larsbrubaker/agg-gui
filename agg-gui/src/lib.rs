//! # agg-gui
//!
//! A Rust GUI framework built on [AGG](https://github.com/larsbrubaker/agg-rust)
//! (Anti-Grain Geometry).
//!
//! ## Architecture
//!
//! ```text
//! Application / Widgets
//!   │
//! GfxCtx (Cairo-style stateful 2D drawing API)
//!   │
//! AGG (rasterization) + Clipper2 (boolean geometry)
//!   │
//! Framebuffer (RGBA8, bottom-up Y-up row order)
//!   │
//! Platform (WGL native / WebGL WASM)
//! ```
//!
//! ## Coordinate system
//!
//! The entire framework uses **first-quadrant (Y-up)** coordinates throughout.
//! Origin is the bottom-left corner of the window. Positive Y goes upward.
//! This is a non-negotiable architectural invariant — see the dev plan for
//! the rationale.
//!
//! ## Module guide
//!
//! - [`widget`] / [`widgets`] — the [`App`] event/layout/paint driver and the
//!   widget set (buttons, text editing, windows, flex layout, menus, …).
//! - [`access`] — the widget tree described for screen readers, which a shell
//!   maps to the platform's accessibility API ([`AccessTree`]).
//! - [`grid`] — where rows and columns are on screen, and where a key moves a
//!   cell cursor; the arithmetic under [`widgets::table`] and grids of your own.
//! - [`draw_ctx`] — the [`DrawCtx`] drawing trait every widget paints
//!   through; [`gfx_ctx`] is the software AGG implementation.
//! - [`clock`] — the UI clock (real, or virtual for tests) behind every
//!   behavioural time read: animation deadlines, click and tooltip timing.
//! - [`paint_work`](mod@paint_work) — per-thread counts of the raster work
//!   paints do (widget backbuffers, text masks), for tests and diagnostics
//!   that compare frames.
//! - [`ui_thread`] — work queued for the UI thread (`run_on_idle`, delays,
//!   intervals), drained by the shells each frame; failures in it reach
//!   [`unhandled`]'s per-thread handler ([`report_unhandled`]).
//! - [`frame_policy`] / [`shell_input`] — what every shell (native, web,
//!   headless test driver) decides around a frame (layout key, needs-layout,
//!   whether to paint) and the input bookkeeping between OS events and the
//!   [`App`] entry points ([`shell_input::InputForwarder`]);
//!   [`frame_demand`] is how a shell whose loop sleeps while idle hears that
//!   a request was made outside its loop.
//! - [`frame_capture`] — a one-shot capture of the next drawn frame (or a
//!   region of it) that app code asks for and every shell serves.
//! - [`theme`] — dark / light / system visuals read via `ctx.visuals()`.
//! - [`system_theme`] — the OS light / dark setting behind `ThemePreference::System`.
//! - [`overlay_insets`] + [`widgets::ReserveInset`] + [`card`] — safe-area
//!   overlay placement: reserved screen edges (the on-screen keyboard
//!   reserves itself), and anchored info cards that measure, word-wrap,
//!   flip, and clamp so floating content never hides under sibling chrome.
//! - [`input_profile`] / [`ux_scale`] — touch-device detection and the
//!   mobile UX zoom; [`widgets::on_screen_keyboard`] is the in-canvas
//!   keyboard with keyboard-avoidance handled by [`App::layout`].
//! - `winit_adapter` (feature `winit-adapter`) and, on WASM,
//!   `web_adapter` (`install_keyboard_listeners` = typing + clipboard
//!   for any browser shell) — platform glue. The `agg-gui-shell` (native)
//!   and `agg-gui-web-shell` (browser) crates add turn-key runners on top.
//!
//! ## Reflection (the `reflect` feature)
//!
//! Reflection uses `bevy_reflect`, the most complete reflection system in
//! the Rust ecosystem, adopted while the reflected surface is small rather
//! than retrofitted later. One registry of typed values can serve four
//! things: the inspector's typed property editors, one serialization path
//! for saved state (window positions, theme, inspector state), project files
//! that are trees of configurable values, and animation that tweens any
//! field by its string path (`"props.value"`). Today it drives the inspector:
//! the typed property dump (`widget/tree_inspector/mod.rs`) and live editing
//! (`widget/tree_inspector/edit.rs`).
//!
//! The `reflect` cargo feature is on by default and is the only thing that
//! pulls in `bevy_reflect`, pinned to one minor version because its API
//! breaks between them. Every reflection item is behind
//! `cfg(feature = "reflect")`, so a consumer that wants a smaller dependency
//! tree turns default features off. The library crates that depend on
//! agg-gui with its default features off (`agg-gui-wgpu`, `agg-gui-shell`,
//! `agg-gui-web-shell`, `node-editor`) and the demo crates have a `reflect`
//! feature that forwards to this one, so turning it back on reaches agg-gui.
//!
//! What derives `Reflect`, under `cfg_attr(feature = "reflect", ...)`:
//! - value types: [`Color`], [`Point`], [`Size`], [`Rect`], [`Insets`],
//!   [`WidgetBase`], [`ThemePreference`], [`AccentColor`], [`Visuals`] and
//!   [`SpinnerSize`]. [`HAnchor`] and [`VAnchor`] are bit-flag newtypes over
//!   `u8`, marked `#[reflect(opaque)]` so they are treated as one value: a
//!   single bit means nothing on its own;
//! - saved-state structs: [`OsWindowState`] and [`InspectorSavedState`];
//! - widgets, through a companion `*Props` struct rather than the widget
//!   itself: the pattern, why, and the steps to convert a widget are on
//!   `Widget::as_reflect` (`widget/widget_trait.rs`).
//!
//! Reflection reaches the values inside widgets, never the widget tree:
//! saving and restoring a whole tree would fail. Children are
//! `Box<dyn Widget>`, which would need a registry of every concrete widget
//! type and a way to build each by name; shared `Rc<RefCell<…>>` state has
//! an identity a round trip cannot keep; and building a widget is imperative
//! (fonts, callbacks, host state). Trees are built in code, and saved values
//! are reflected into them.

pub mod access;
pub mod animation;
pub mod app_state;
pub mod card;
pub mod clipboard;
/// How a browser `paste` event becomes a paste (text, HTML, picture, or all).
/// Pure logic, compiled for tests too so it is checked natively; used by
/// `web_paste`.
#[cfg(any(test, target_arch = "wasm32"))]
mod clipboard_paste;
pub mod clock;
pub mod color;
pub mod confetti;
pub mod cursor;
mod curve_flattening;
pub mod device_scale;
pub mod draw_cell;
pub mod draw_ctx;
pub mod draw_trace_log;
pub mod event;
pub mod focus;
pub mod font_settings;
pub mod fonts;
pub mod frame_capture;
pub mod frame_demand;
pub mod frame_policy;
pub mod framebuffer;
pub mod fullscreen;
pub mod gamepad;
pub mod geometry;
pub mod gfx_ctx;
pub mod gl_renderer;
pub mod grid;
pub mod grid_pixels;
mod http_fetch;
pub mod icon_font;
pub mod icon_image;
pub mod image_budget;
pub mod image_density;
pub mod image_sequence;
pub mod ime;
pub mod input_profile;
pub mod layout_props;
pub mod lcd_coverage;
pub mod lcd_display_detection;
pub mod lcd_gfx_ctx;
pub mod overlay_insets;
pub mod paint_work;
pub mod paints;
pub mod persistence;
pub mod pixel_bounds;
pub mod platform;
pub mod screenshot;
pub mod selection_control_size;
pub mod shared_size_group;
pub mod shell_input;
pub mod snap;
pub mod stock_icons;
pub mod svg;
pub mod svg_editor;
pub mod system_theme;
pub mod text;
pub mod theme;
pub mod tilt;
pub mod timestep;
pub mod touch_emulation;
pub mod touch_points;
pub mod touch_state;
pub mod trackpad_pinch;
pub mod trackpad_pinch_fingers;
pub mod ui_thread;
pub mod undo;
pub mod unhandled;
pub mod ux_scale;
pub mod vector_icon;
#[cfg(target_arch = "wasm32")]
pub mod wasm_clipboard;
/// Wheel-delta normalization for shells: OS / DOM scroll deltas → the
/// *notch* count `Event::MouseWheel` carries.
pub mod wheel;
pub mod wheel_axes;
pub mod widget;
pub mod widget_background;
pub mod widgets;

/// Adapter helpers bridging `winit` types (keyboard, mouse, modifiers,
/// cursor) to this crate's input/cursor types.  Enabled with the
/// `winit-adapter` feature so consumers that don't use winit don't pull
/// the dep.
#[cfg(feature = "winit-adapter")]
pub mod winit_adapter;

/// Adapter helpers for web/JS targets — DOM KeyboardEvent key-string →
/// [`Key`] parser and CSS cursor-name for [`CursorIcon`].  Compiled only
/// for `wasm32` targets.
#[cfg(target_arch = "wasm32")]
pub mod web_adapter;

/// The browser `paste` listener `web_adapter` installs (text, HTML and pictures).
#[cfg(target_arch = "wasm32")]
mod web_paste;

/// Which forwarded browser keydowns suppress the browser's default action.
/// Pure logic, compiled everywhere so its tests run natively; used by
/// `web_adapter`.
mod web_key_policy;
pub use web_key_policy::{
    claim_web_key, claim_web_key_chord, claim_web_shortcut, is_web_key_chord_claimed,
    is_web_key_claimed, is_web_shortcut_claimed, release_web_key, release_web_key_chord,
    release_web_shortcut,
};

// Re-export the most commonly used types at the crate root.
pub use access::{
    access_word_starts, AccessAction, AccessActionKind, AccessExt, AccessMask, AccessNode,
    AccessNodeId, AccessPopup, AccessPosition, AccessRange, AccessRole, AccessSnapshotNode,
    AccessText, AccessTextLine, AccessTextPosition, AccessTextRun, AccessTextSelection,
    AccessToggled, AccessTree, AccessUpdate, AccessVirtualChild, ACCESS_TEXT_LIMIT,
};
pub use app_state::{OsWindowHandle, OsWindowState};
pub use color::Color;
pub use cursor::{
    current_cursor_icon, invalidate_cursor, reset_cursor_icon, set_cursor_icon, CursorIcon,
    WindowCursor,
};
pub use device_scale::{device_scale, set_device_scale};
pub use draw_cell::{DrawCell, DrawRefCell, DrawRefMut};
pub use draw_ctx::{DrawCtx, FillRule, GlPaint, ImageSampling};
pub use event::{
    current_modifiers, mouse_button_held, physical_key, window_is_active, with_physical_key,
    DroppedFileData, Event, EventResult, Key, Modifiers, MouseButton,
};
pub use font_settings::current_typography_epoch;
pub use framebuffer::Framebuffer;
pub use geometry::{Point, Rect, Size};
pub use gfx_ctx::GfxCtx;
pub use http_fetch::{fetch_bytes, FetchResult};
pub use icon_image::{IconImage, IconPixelFilter};
pub use image_budget::{fits_decode_budget, MAX_ANIMATION_BYTES, MAX_DECODED_IMAGE_BYTES};
pub use image_density::{encode_png_rgba_at_density, image_pixel_density};
pub use layout_props::{resolve_fit_or_stretch, HAnchor, Insets, VAnchor, WidgetBase};
pub use paint_work::{paint_work, PaintWork};
pub use platform::{current_platform, platform_from_name, set_platform, Platform};
pub use screenshot::ScreenshotHandle;
pub use selection_control_size::{
    selection_control_size, set_selection_control_size, SelectionControlSize,
};
pub use snap::{
    compute_snap, next_snap_id, ResizeEdge as SnapResizeEdge, SnapGuide, SnapId, SnapMode,
    SnapOverlay, SnapResult, Snappable, DEFAULT_THRESHOLD as SNAP_DEFAULT_THRESHOLD,
};
pub use stock_icons::paint_panel_left_icon;
#[cfg(feature = "svg-text")]
pub use svg::svg_fontdb_from_font_data;
pub use svg::{
    compare_svg_rgba, parse_svg, render_svg, render_svg_at_size, render_svg_at_size_with_options,
    render_svg_at_size_with_resources, render_svg_to_framebuffer,
    render_svg_to_framebuffer_at_size, render_svg_to_framebuffer_at_size_with_options,
    render_svg_to_framebuffer_at_size_with_resources, render_svg_to_framebuffer_with_options,
    render_svg_to_lcd_buffer, render_svg_to_lcd_buffer_at_size,
    render_svg_to_lcd_buffer_at_size_with_options, render_svg_to_lcd_buffer_at_size_with_resources,
    render_svg_to_lcd_buffer_with_options, render_svg_tree, render_svg_tree_at_size,
    render_svg_tree_region_at_size, render_svg_tree_region_to_framebuffer_at_size,
    render_svg_tree_to_framebuffer, render_svg_tree_to_framebuffer_at_size,
    render_svg_tree_to_lcd_buffer, render_svg_tree_to_lcd_buffer_at_size, render_svg_with_options,
    set_default_svg_parse_options, SvgCompareResult, SvgCompareThresholds, SvgParseOptions,
    SvgRenderError, SvgTree, DEFAULT_ALPHA_TOLERANCE, DEFAULT_MISMATCH_RATIO,
    DEFAULT_OPAQUE_RGB_TOLERANCE, DEFAULT_TRANSLUCENT_RGB_TOLERANCE, DEFAULT_VISUAL_RGB_TOLERANCE,
};
pub use system_theme::{detect_system_theme, system_theme_cached, SYSTEM_THEME_REFRESH};
pub use text::{
    elide_text, elide_to_width, ellipsize_to_width, ellipsize_with, measure_text_metrics,
    EllipsisMode, Font, TextDirection, TextMetrics, TextScript, TextShapeHints,
};
pub use theme::{
    current_thread_visuals_epoch, current_visuals, current_visuals_epoch, set_visuals, AccentColor,
    ThemePreference, Visuals,
};
pub use timestep::{FixedTimestep, StepBatch, FIXED_DT, MAX_STEPS_PER_DRAW, SIMULATION_HZ};
pub use touch_emulation::{
    claim_long_press_drag, last_press_raises_on_screen_keyboard, last_press_was_pen,
    last_press_was_touch, long_press_cue, on_long_press, set_long_press_ring_drawn,
    touch_pan_travel, EmuCmd, LongPressCue, TouchMouseEmu, LONG_PRESS_CUE_DELAY, LONG_PRESS_DELAY,
    LONG_PRESS_SLOP, TOUCH_SCROLL_THRESHOLD,
};
pub use touch_state::{current_multi_touch, MultiTouchInfo, TouchDeviceId, TouchId, TouchPhase};
pub use trackpad_pinch_fingers::{
    TrackpadGesturePhase, TrackpadPinchFingers, VIRTUAL_TRACKPAD_DEVICE,
};
pub use undo::{DoUndoActions, Settings as UndoerSettings, UndoBuffer, UndoRedoCommand, Undoer};
pub use unhandled::report_unhandled;
#[cfg(feature = "reflect")]
pub use widget::{apply_inspector_edit, reflect_fields, InspectorEdit};
pub use widget::{
    apply_widget_base_edit, collect_inspector_nodes, current_mouse_world, current_viewport,
    debug_draw_report, event_pointer_local, event_rect_to_root, event_root_transform,
    find_widget_by_id, find_widget_by_id_mut, find_widget_by_type, find_widget_screen_rect,
    find_widget_visible_rect, logical_root_transform, nearest_clear_spot, observe_events,
    painted_over, under_mouse_state_of, visible_root_rect, walk_painted, App, BackbufferKind,
    BackbufferSpec, BackbufferState, EventObserver, InspectorNode, InspectorOverlay, NamedTarget,
    PaintWalk, TextRevision, TextSelection, UnderMouseState, Widget, WidgetAnchor, WidgetBaseEdit,
    WidgetBaseField, WidgetId,
};
pub use widget_background::{render_background, render_progress_fill};
pub use widgets::{
    clear_remote_image_loader_on_this_thread, color_wheel_picker_dialog,
    color_wheel_picker_dialog_with_on_close, current_scroll_style, current_scroll_visibility,
    decode_image_bytes, default_remote_image_loader, heading_slug, paint_sparkline,
    remote_image_loader_on_this_thread, remote_images_in_flight,
    remote_images_in_flight_on_this_thread, reserve_text_headroom, set_default_remote_image_loader,
    set_remote_image_loader_on_this_thread, set_scroll_style, set_scroll_visibility,
    set_tooltip_timings, shared_frame_history, shared_run_mode, single_font_resolver,
    text_buffer_capacity, text_with_headroom, tooltip_timings, Align, Align2, AnchorChoice,
    AnchorPicker, AnchorSide, BarTab, BarTabResponse, Button, CellInfo, Checkbox, ClickAwayAction,
    Clickable, CloseReason, CollapseSide, CollapsingHeader, ColorPicker, ColorWheelPicker,
    ComboBox, ComboBoxDisabledStyle, ComboBoxFontRefresh, ComboBoxStateStyle, ComboBoxStyle,
    Conditional, Container, DecodedImage, DocumentTab, DocumentTabs, DocumentTabsEvent, DragValue,
    FlexColumn, FlexRow, FlowLeftRightWithWrapping, FrameHistory, GroupBox, HandleShape, HardBreak,
    HeaderInfo, HighlightSpan, HttpRemoteImageLoader, Hyperlink, ImageView, InspectorPanel,
    InspectorSavedState, Label, LabelAlign, LoadedImage, MarkdownBlockKind, MarkdownHeading,
    MarkdownTableCell, MarkdownView, MenuBar, MenuBarStrip, MenuEntry, MenuItem, MenuResponse,
    MenuSelection, MenuShortcut, ModalSheet, NodeGlyph, NodeIcon, Opacity, Padding,
    PerformanceView, Popup, PopupClickOutcome, PopupCloseBehavior, PopupMenu, ProgressBar, QrView,
    RadioButton, RadioGroup, Rebuilder, RectAlign, RemoteImageDone, RemoteImageLoader, ReorderList,
    Resize, ResponsiveImageWidget, RichCommand, RichDoc, RichEditHandle, RichTextEdit,
    RichTextToolbar, RichTextView, RowMove, RunMode, RunModeDesc, RunModeRow, Scene,
    SceneTransform, ScrollAlign, ScrollBarColor, ScrollBarKind, ScrollBarStyle,
    ScrollBarVisibility, ScrollThumbRest, ScrollView, SegmentedControl, Separator,
    SharedFrameHistory, SharedResolver, ShortcutKey, SizedBox, SkipIfFirstSpace, Slider,
    SliderClamping, SliderOrientation, SliderStyle, Spacer, Spinner, SpinnerSize, Splitter,
    SplitterCollapsed, SplitterRatio, Stack, StatefulHighlighter, TabView, Table, TableBuilder,
    TableColumn, TableKeyboard, TableRows, TextArea, TextAreaHistory, TextAreaScrollInfo,
    TextEditState, TextField, TextHAlign, TextVAlign, Toast, ToastHost, ToastId, ToastKind, Toasts,
    ToggleSwitch, ToggleSwitchStyle, Tooltip, TooltipTimings, TopMenu, TreeView, TreeViewEvent,
    TumbleCube, TumbleCubeCamera, Window, WrapRow, DEFAULT_COLUMN_GAP, DEFAULT_ROW_GAP,
};

// The read-only scroll bar query (`ScrollView::scroll_bar_properties`) and
// the bars' animation times.
pub use widgets::{
    ScrollBarAxisProperties, ScrollBarProperties, ScrollFadedEdges, DEFAULT_SCROLL_EDGE_GUARD,
    SCROLL_BAR_FADE_SECS, SCROLL_BAR_GROW_SECS,
};

// Re-export AGG types so callers don't need to import agg-rust directly.
pub use agg_rust::comp_op::CompOp;
pub use agg_rust::math_stroke::{LineCap, LineJoin};
pub use agg_rust::trans_affine::TransAffine;

#[cfg(test)]
mod tests;
