//! Coordinate system invariant tests.
//!
//! These tests guard the first-quadrant (Y-up) invariant at the framebuffer
//! and GfxCtx layers. They run on every commit.

use crate::{
    App, Button, Color, ComboBox, CompOp, Container, FlexColumn, FlexRow, Framebuffer, GfxCtx, Key,
    Modifiers, MouseButton, ScrollBarColor, ScrollBarKind, ScrollBarStyle, ScrollView, Size,
    SizedBox, Splitter, TabView, TextField, ToggleSwitch, Widget,
};

/// Sample RGBA at pixel (x, y) in a framebuffer.
/// (x=0, y=0) is the bottom-left corner in Y-up space.
fn sample(fb: &Framebuffer, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * fb.width() + x) * 4) as usize;
    let p = fb.pixels();
    [p[idx], p[idx + 1], p[idx + 2], p[idx + 3]]
}

fn is_white(pixel: [u8; 4]) -> bool {
    pixel[0] > 200 && pixel[1] > 200 && pixel[2] > 200
}

fn is_red(pixel: [u8; 4]) -> bool {
    pixel[0] > 200 && pixel[1] < 50 && pixel[2] < 50
}

fn is_dark(pixel: [u8; 4]) -> bool {
    pixel[0] < 50 && pixel[1] < 50 && pixel[2] < 50
}

const TEST_FONT: &[u8] = include_bytes!("../../demo/assets/CascadiaCode.ttf");

// ---------------------------------------------------------------------------
// Phase 1 — coordinate system invariants
// ---------------------------------------------------------------------------

mod absolute_layout;
mod anchor_picker_tooltip;
mod arc_to_join;
mod async_state_retained_layer;
mod async_wakeup_paint;
mod back_buffer_tests;
mod backbuffer_scale;
mod button_click_focus;
mod button_click_semantics;
mod capture_reorder;
mod captured_drag;
mod caret_deadline;
mod clear_spot;
mod clickable;
mod clip_path_software;
mod color_clickaway;
mod color_dialog_overlay;
mod color_wheel_picker;
mod crossed_limits;
mod curve_scale;
mod default_action;
mod disabled_field_focus;
/// A point drawn at Y=10 in a 100×100 buffer must be near the BOTTOM of the
/// buffer (low row index), not the top. This verifies the Y-up invariant at
/// the framebuffer level.
mod draw_report;
mod drawing;
mod ellipse_path;
mod event_pointer;
mod fitted_layout;
mod flex_column_stretch;
mod flex_cross_center_unbounded;
mod flex_empty_and_capped;
mod flex_gap;
mod flex_integer_bounds;
mod focus;
mod focus_blur;
mod focus_follows_rebuilt_list;
mod focus_follows_replacement;
mod focus_replaced_subtree;
mod focus_replacement_keeps_selection;
mod focus_replacement_text_revision;
mod framebuffer_size;
mod horizontal_wheel_routing;
mod hover_cursor_tests;
mod hover_enter_leave;
mod hover_leaves_before_enters;
mod hover_under_still_pointer;
mod huge_offset_blit;
mod icon_font_tests;
mod image_icons;
mod image_sampling;
mod inspector_hover;
mod inspector_tests;
mod inspector_tree;
mod inspector_widget_hooks;
mod keyboard_lift;
mod keyboard_lift_harness;
mod keyboard_lift_offscreen;
mod keyboard_lift_overlays;
mod keyboard_lift_popups;
mod keyboard_lift_tooltips;
mod keyboard_modal_clamp;
mod keyboard_resized_layout;
mod label_bold;
mod label_break_long_words;
mod label_descenders;
mod label_ellipsis;
mod label_ellipsis_mode;
mod label_hidpi_backbuffer;
mod label_left_to_right;
mod label_theme;
mod layer_compositing;
mod layout_lcd;
mod layout_limits;
mod layout_request;
mod lcd_backbuffer_collapse;
mod lcd_backbuffer_opacity_gate;
mod lcd_rounded_window;
mod lcd_text_at_scale;
mod line_box_snapped;
mod logical_root_transform;
mod modal_button_hover;
mod modal_hover_clear;
mod mouse_button_held;
mod mouse_down_focus_grab_tests;
mod nested_child_transform;
mod press_on_hidden_widget;
mod stale_capture_ancestor;
mod stale_path_removed_widget;
mod tab_key_shows_focus;
mod try_set_hooks;
// Loopback HTTP server: native only.
mod additive_image_blit;
mod container_fit_in_row;
mod ctrl_page_keys;
mod ime_input;
#[cfg(not(target_arch = "wasm32"))]
mod markdown_image_visibility;
mod menu_hidpi_scale;
mod menu_rows_by_press;
mod menu_submenu_tap_close;
mod menu_system_paste;
mod modal_hover_outside;
mod modal_sheet_keys;
mod modal_sheet_move;
mod modal_sheet_resize;
mod modal_sheet_room;
mod modal_wheel_outside;
mod multi_touch_routing;
mod on_screen_keyboard;
mod on_screen_keyboard_autocorrect;
mod on_screen_keyboard_autocorrect_edges;
mod on_screen_keyboard_backspace_repeat;
mod on_screen_keyboard_cursor;
mod on_screen_keyboard_cursor_edges;
mod on_screen_keyboard_cursor_editors;
mod on_screen_keyboard_cursor_snapshot;
mod on_screen_keyboard_enter;
mod on_screen_keyboard_label_font;
mod on_screen_keyboard_landscape;
mod on_screen_keyboard_longpress;
mod on_screen_keyboard_mouse_focus;
mod on_screen_keyboard_preview;
mod on_screen_keyboard_strip;
mod on_screen_keyboard_strip_stale;
mod on_screen_keyboard_touch;
mod on_screen_keyboard_voice;
mod on_screen_keyboard_voice_last_input;
mod on_screen_keyboard_voice_rebuild;
mod on_screen_keyboard_voice_session;
mod on_screen_keyboard_zoom;
mod opacity;
pub(crate) mod paint_recorder;
mod paint_walk;
mod paint_work;
mod platform_multi_click;
mod platform_surface_bounds_tests;
mod pointer_modifiers;
mod popup_tab;
mod preview_event;
mod radio_button;
mod rasterizer_clip;
mod rebuilt_at_reused_addresses;
#[cfg(feature = "reflect")]
mod reflect_roundtrip;
mod reserve_inset;
mod retained_app_origin;
mod retained_layers;
mod rich_toolbar_color_overlay;
mod root_transform_layers;
mod root_transform_paint_clip;
mod rotated_image_blit;
mod rotated_lcd_text;
mod row_overflow;
mod scene_focus;
mod scroll_bar_appearance_tests;
mod scroll_bar_classic_style_tests;
mod scroll_bar_default_visibility;
mod scroll_bar_device_scale_tests;
mod scroll_fit_height;
mod scroll_fixtures;
mod scroll_offsets;
mod scroll_overflow_tolerance;
mod scroll_relayout;
mod scroll_solid_reserve;
mod scroll_view;
mod scroll_view_downcast;
mod scroll_view_fling;
mod scroll_view_settles;
mod scroll_zoom_drop_pass_through;
mod scrollable_touch_pan;
mod scrollable_widget;
mod scrollable_widget_options;
mod scrolling_area_device_scale;
mod shared_column_width_tests;
mod shared_size_group_tests;
mod shell_input;
mod snap_effective_scale;
mod splitter_collapse_tab;
mod splitter_collapse_tab_sides;
mod stack_aligned;
mod stock_icons;
mod stroke_defaults;
mod svg_icon_lcd_tests;
mod table;
mod table_access;
mod table_fixtures;
mod table_frozen;
mod table_frozen_views;
mod table_keyboard;
mod table_look;
mod table_perf;
mod table_scroll_columns;
mod text_defaults;
mod text_field_select_all;
mod text_toggle_repaint_tests;
mod text_vertical_metrics;
mod theme_preference;
mod toast;
mod tool_tip_activation;
mod tool_tip_after_deactivate;
mod tool_tip_device_scale;
mod tool_tip_placement;
mod tooltip_hover_redraw;
mod tooltip_lines_keys;
mod tooltip_window_hover;
mod touch_long_press;
mod touch_pan_fixtures;
mod touch_scroll;
mod touch_tap_landing_point;
mod touch_tap_tolerance;
mod touch_targets;
mod touch_text_area_selection;
mod touch_text_selection;
mod touch_text_selection_clips;
mod touch_text_selection_guards;
mod touch_text_selection_keyboard;
mod trackpad_pinch;
mod trackpad_pinch_fingers;
mod trackpad_scroll_axis;
mod tree_view;
mod tree_view_api;
mod tree_view_ellipsis;
mod tree_view_late_content_clipping;
mod tree_view_perf;
mod tree_view_tooltip;
mod type_face_printer_line_spacing_tests;
mod under_mouse_state;
mod wheel_occlusion_routing;
mod widget_cursors;
mod widget_enabled;
mod widget_names;
mod widget_visible_rect;
mod widgets;
mod window_fade_tests;
mod window_keeps_keyboard;
mod window_layout;
mod window_maximize;
mod window_snap_coords;
mod window_tight_fit_room;
mod window_title_buttons;
mod window_widget_options_tests;
mod window_widget_resize_tests;
mod window_widget_title_bar_drag_tests;
mod windowing;
mod zoomed_child_drawn_at_layout;
