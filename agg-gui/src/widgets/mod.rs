//! The widget library: every concrete [`Widget`](crate::widget::Widget)
//! agg-gui ships, plus their re-exports.

/// Implements [`Widget::as_any`](crate::widget::Widget::as_any) and
/// [`Widget::as_any_mut`](crate::widget::Widget::as_any_mut) as `Some(self)`
/// inside an `impl Widget for T` block, so callers holding a `&dyn Widget`
/// can downcast to the core widget types.
macro_rules! widget_as_any {
    () => {
        fn as_any(&self) -> Option<&dyn std::any::Any> {
            Some(self)
        }
        fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
            Some(self)
        }
    };
}
pub(crate) use widget_as_any;

/// How a control that is on or off tells a screen reader which.
pub(crate) fn access_toggled(on: bool) -> crate::access::AccessToggled {
    if on {
        crate::access::AccessToggled::On
    } else {
        crate::access::AccessToggled::Off
    }
}

pub mod absolute_layout;
mod access_line;
#[cfg(test)]
mod access_tests;
pub mod anchor_picker;
pub mod button;
pub mod button_theme;
pub mod checkbox;
pub mod chevron;
pub mod clickable;
pub mod collapsing_header;
pub mod color_picker;
pub mod color_wheel_picker;
pub mod combo_box;
pub mod conditional;
pub mod container;
pub mod document_tabs;
pub mod drag_value;
pub mod flex;
pub mod flex_row;
mod flex_share;
pub mod flow_left_right_with_wrapping;
pub mod flow_wrap_row;
pub mod group_box;
pub mod hyperlink;
pub mod image_view;
pub mod inspector;
pub(crate) mod inspector_props;
pub mod label;
pub mod markdown;
/// The rich Markdown editor's document model (agg-sharp's `Markdig.Agg.Editing`).
pub mod markdown_editing;
pub mod menu;
pub mod modal_sheet;
pub mod multi_click;
pub mod named;
pub mod number_edit;
pub mod on_screen_keyboard;
pub mod opacity;
pub mod performance;
pub mod popup;
pub mod primitives;
pub mod progress_bar;
pub mod property_row;
pub mod qr_view;
pub mod radio_button;
pub mod radio_group;
pub mod rebuilder;
pub mod reorder_list;
pub(crate) mod reorder_slots;
pub mod reserve_inset;
pub mod resize;
pub mod responsive_image_widget;
pub mod rich_text;
pub mod scene;
pub mod scroll_view;
/// Shared scrollbar geometry, hit-testing, and painting: the same thumb
/// every `ScrollView` shows, reusable by widgets that own their offset.
pub mod scrollbar;
pub mod segmented;
pub(crate) mod simple_align;
pub mod slider;
pub mod slider_math;
pub mod spacers;
pub mod spinner;
pub mod splitter;
pub mod splitter_bar_tab;
pub mod tab_view;
pub mod table;
pub mod text_area;
pub mod text_caret_navigation;
pub mod text_context_menu;
pub mod text_field;
pub mod text_field_core;
pub mod text_key_bindings;
pub mod text_suggestion;
pub mod toast;
pub mod toggle_switch;
pub mod tooltip;
pub(crate) mod touch_selection;
pub mod tree_view;
pub mod tumble_cube;
pub mod weighted_wrap_row;
pub mod window;
pub mod window_title_bar;

pub use absolute_layout::AbsoluteLayout;
pub use anchor_picker::{AnchorChoice, AnchorPicker, AnchorSide};
pub use button::{Button, ButtonIcon, ButtonTheme};
pub use checkbox::Checkbox;
pub use chevron::{ChevronWidget, CHEVRON_SIZE};
pub use clickable::Clickable;
pub use collapsing_header::CollapsingHeader;
pub use color_picker::ColorPicker;
pub use color_wheel_picker::{
    color_wheel_picker_dialog, color_wheel_picker_dialog_with_on_close, ColorWheelPicker,
};
pub use combo_box::{
    ComboBox, ComboBoxDisabledStyle, ComboBoxFontRefresh, ComboBoxStateStyle, ComboBoxStyle,
};
pub use conditional::Conditional;
pub use container::Container;
pub use document_tabs::{DocumentTab, DocumentTabs, DocumentTabsEvent};
pub use drag_value::DragValue;
pub use flex::{FlexColumn, DEFAULT_COLUMN_GAP, DEFAULT_ROW_GAP};
pub use flex_row::FlexRow;
pub use flow_left_right_with_wrapping::{
    FlowLeftRightWithWrapping, HardBreak, RowSpacer, SkipIfFirstSpace, WrapRow,
};
pub use group_box::GroupBox;
pub use hyperlink::Hyperlink;
pub use image_view::ImageView;
pub use inspector::{InspectorPanel, InspectorSavedState};
pub use label::{Label, LabelAlign};
pub use markdown::{
    clear_remote_image_loader_on_this_thread, decode_image_bytes, default_remote_image_loader,
    heading_slug, remote_image_loader_on_this_thread, remote_images_in_flight,
    remote_images_in_flight_on_this_thread, set_default_remote_image_loader,
    set_remote_image_loader_on_this_thread, DecodedImage, HttpRemoteImageLoader, LoadedImage,
    MarkdownBlockKind, MarkdownHeading, MarkdownTableCell, MarkdownView, RemoteImageDone,
    RemoteImageLoader,
};
pub use menu::{
    MenuBar, MenuBarStrip, MenuEntry, MenuItem, MenuResponse, MenuSelection, MenuShortcut,
    PopupMenu, ShortcutKey, TopMenu,
};
pub use modal_sheet::ModalSheet;
pub use named::Named;
pub use number_edit::{
    NumberCommit, NumberEdit, NumberEditError, NumberEditOptions, NumberFormat, TextValueParser,
};
pub use opacity::Opacity;
pub use performance::{
    paint_sparkline, shared_frame_history, shared_run_mode, FrameHistory, PerformanceView, RunMode,
    RunModeDesc, RunModeRow, SharedFrameHistory,
};
pub use popup::{Align, Align2, Popup, PopupClickOutcome, PopupCloseBehavior, RectAlign};
pub use primitives::{Padding, SizedBox, Stack};
pub use progress_bar::ProgressBar;
pub use property_row::{
    enum_variant_at, paint_editor_only, paint_row, EditorKind, NodeFieldAttrs, NumberAttrs,
    RowValue, VisibleWhen,
};
pub use qr_view::QrView;
pub use radio_button::{check_child as check_radio_child, RadioButton};
pub use radio_group::RadioGroup;
pub use rebuilder::Rebuilder;
pub use reorder_list::ReorderList;
pub use reserve_inset::{ReserveInset, ReservedEdge};
pub use resize::Resize;
pub use responsive_image_widget::ResponsiveImageWidget;
pub use rich_text::{
    apply_command, range_common_style, single_font_resolver, style_at, Block, CommonStyle, DocPos,
    DocRange, InlineStyle, ListKind, RichCommand, RichDoc, RichEditHandle, RichTextEdit,
    RichTextToolbar, RichTextView, SharedResolver, TextRun,
};
pub use scene::{Scene, SceneTransform};
pub use scroll_view::{
    current_scroll_style, current_scroll_visibility, set_scroll_style, set_scroll_visibility,
    ScrollBarAxisProperties, ScrollBarColor, ScrollBarKind, ScrollBarProperties, ScrollBarStyle,
    ScrollBarVisibility, ScrollFadedEdges, ScrollThumbRest, ScrollView, DEFAULT_SCROLL_EDGE_GUARD,
};
pub use scrollbar::{OVERFLOW_TOLERANCE, SCROLL_BAR_FADE_SECS, SCROLL_BAR_GROW_SECS};
pub use segmented::SegmentedControl;
pub use slider::{HandleShape, Slider, SliderClamping, SliderOrientation, SliderStyle};
pub use spacers::{Separator, Spacer};
pub use spinner::{Spinner, SpinnerSize};
pub use splitter::{Splitter, SplitterRatio};
pub use splitter_bar_tab::{BarTab, BarTabResponse, CollapseSide, SplitterCollapsed};
pub use tab_view::TabView;
pub use table::{
    clip_text_to_width as table_clip_text_to_width, CellInfo, CellPainter, ColumnSize, HeaderClick,
    HeaderInfo, HeaderPainter, RowMove, RowPredicate, Table, TableBuilder, TableColumn,
    TableKeyboard, TableRows,
};
pub use text_area::{
    reserve_text_headroom, text_with_headroom, HighlightSpan, StatefulHighlighter, TextArea,
    TextAreaHistory, TextAreaScrollInfo, TextHAlign, TextVAlign, DEFAULT_UNDO_BYTE_BUDGET,
    MAX_UNDO_STEPS, MIN_UNDO_STEPS,
};
pub use text_context_menu::{TextContextMenu, TextMenuAction};
pub use text_field::{TextField, TextFieldTheme};
pub use text_field_core::{text_buffer_capacity, TextEditState};
pub use text_suggestion::{
    TextSuggestion, TextSuggestionController, TextSuggestionList, TextSuggestionProvider,
};
pub use toast::{
    PaintedToast, Toast, ToastHost, ToastId, ToastKind, Toasts, DEFAULT_TOAST_DURATION,
    ERROR_TOAST_DURATION,
};
pub use toggle_switch::{ToggleSwitch, ToggleSwitchStyle};
pub use tooltip::{
    set_tooltip_placement, set_tooltip_timings, tooltip_placement, tooltip_timings, Tooltip,
    TooltipPlacement, TooltipTimings,
};
pub use tree_view::{NodeGlyph, NodeIcon, ScrollAlign, TreeView, TreeViewEvent};
pub use tumble_cube::{TumbleCube, TumbleCubeCamera, TumbleCubeGpuRenderer};
pub use weighted_wrap_row::WeightedWrapRow;
pub use window::{ClickAwayAction, CloseReason, Window, WindowShadow};
