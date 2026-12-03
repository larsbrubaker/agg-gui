//! Central tooltip controller — the first-class, wrapper-free tooltip path.
//!
//! Any widget can declare hover help by storing a string in its
//! [`WidgetBase::tooltip`](crate::layout_props::WidgetBase::tooltip) (via
//! [`Widget::with_tooltip`](crate::widget::Widget::with_tooltip)). Once per
//! frame the [`App`](crate::widget::App) finds the deepest hovered widget whose
//! [`tooltip_text`](crate::widget::Widget::tooltip_text) is `Some` and feeds it
//! to [`begin_frame`]. Surfaces that are not widgets — `PopupMenu` rows with a
//! `MenuItem::tooltip` — offer their hovered tip while they paint
//! ([`offer_overlay_target`]), and after the global-overlay pass
//! [`finish_frame`] feeds the winner (overlay first, then widget) to
//! [`drive`]. This module owns the single, app-wide state machine that
//! decides *when* a tip is visible and, while it is, submits it to the shared
//! [`render`](super::render) queue, drained after the global-overlay pass so
//! the tip paints above all clips, menus and modal layers.
//!
//! # One tip, app-wide
//!
//! There is exactly one controller (a thread-local — the GUI is single
//! threaded, matching [`super::timings`] / [`super::render`]). Because it keys
//! off the deepest *tipped* widget, only one tip is ever live. It shares the
//! reshow window in [`super::timings`] with the legacy [`Tooltip`](super::Tooltip)
//! wrapper, so moving between a wrapped control and a `with_tooltip` control
//! still gets the fast "reshow" delay and never shows two tips at once.
//!
//! # Timing
//!
//! The state machine mirrors [`Tooltip::update_visibility`](super::Tooltip):
//! initial delay → reshow delay when warm → autopop dismiss → hide-on-press /
//! hide-on-leave. It reuses [`super::timings`] wholesale rather than
//! duplicating the delays. No tip shows while a button is held; the window
//! losing activation ends the press as its release would
//! ([`on_window_deactivated`]), since that release goes to another window.
//!
//! # Waking a reactive shell
//!
//! The state machine runs only in a paint, and a reactive shell paints only
//! when the app asks for it. A pointer move that changes which widget would
//! supply the tip therefore asks for a frame itself ([`note_hover_target`],
//! called by the App on every move once the move has reached the widget, so
//! a widget that tips the item under the pointer has updated which item that
//! is): without it, moving between widgets that
//! repaint nothing on hover (disabled toolbar buttons) leaves the last tip up
//! over the wrong widget and never arms the new one. A move that keeps the
//! same tipped widget asks for nothing, so a still window stays idle.
//!
//! # Content
//!
//! By default a tip paints as plain text lines. A host can install a content
//! factory ([`super::set_content_factory`], C# `ToolTipManager.CreateToolTip`)
//! that turns the tip text into a widget; the controller then sizes and paints
//! that widget instead, with the same placement and timing ([`super::content`]).
//!
//! # Font — host contract (required)
//!
//! The tip text is painted with the crate-wide font override
//! ([`font_settings::current_system_font`](crate::font_settings::current_system_font)),
//! read live on every paint so a tip re-renders in the new face the instant the
//! host swaps the system font. **This library is deliberately font-free: it
//! ships no bundled fallback.** Every host MUST call
//! [`font_settings::set_system_font`](crate::font_settings::set_system_font) with
//! a real font at startup, before any tip can appear. When no font is installed
//! the state machine still runs (timing, visibility) but [`Controller::submit`]
//! paints *nothing* — the tip is silently invisible. That is a host-setup bug,
//! not a headless-only edge case: the demos install their default font in
//! `demo-ui::font_init::init` precisely so tips are never blank. Tests install a
//! font explicitly via the same API.

use std::time::Duration;
use web_time::Instant;

use crate::geometry::{Point, Rect};
use crate::text::measure_advance;

use super::events::{dispatch_pending, queue, TooltipEvent};
use super::placement::{place_on_widget, tooltip_placement, TooltipPlacement};
use super::render::{
    current_tooltip_viewport, panel_size, place_panel, submit_tooltip, TooltipRequest,
};
use super::timings::{note_tooltip_visible, tooltip_now, tooltip_timings};
use super::{text_to_lines, TOOLTIP_FONT_SIZE};

/// The single app-wide tip state machine. See the module docs.
#[derive(Default)]
struct Controller {
    /// Identity (child-index path, plus a `Widget::tooltip_key` suffix when
    /// the widget reports one) of the widget/item currently supplying the tip,
    /// used to detect target changes (move to another control or item ⇒
    /// reshow).
    target: Option<Vec<usize>>,
    /// Tip text for the current target.
    text: String,
    /// Latest pointer position in root logical (unlifted) coords — the tip
    /// anchor, from `current_mouse_world`.
    anchor: Point,
    /// When the pointer entered the current target.
    hover_started_at: Option<Instant>,
    /// Delay captured at target-enter: full initial, or the shorter reshow
    /// delay when the subsystem was warm.
    pending_delay: Duration,
    /// Whether the tip is currently visible.
    visible: bool,
    /// When the visible tip appeared, for autopop dismissal.
    tip_shown_at: Option<Instant>,
    /// Suppresses (re)showing until the pointer leaves and re-enters — set on a
    /// press and on autopop, mirroring Windows.
    suppressed: bool,
    /// Whether a mouse button is currently held (tips never show while pressed).
    pointer_down: bool,
    /// Panel rect from the last visible frame, in root logical (unlifted)
    /// coords — exposed to tests to assert edge clamping without paint
    /// introspection. On screen it sits `keyboard lift` higher.
    last_rect: Option<Rect>,
    /// Root logical bounds of the widget supplying the tip, when known: the
    /// [`TooltipPlacement::Widget`] policy centres the tip on it. `None` for
    /// overlay offers (popup rows), which keep the pointer placement.
    owner: Option<Rect>,
}

thread_local! {
    static CONTROLLER: std::cell::RefCell<Controller> =
        std::cell::RefCell::new(Controller::default());
}

impl Controller {
    /// Delay for a hover starting now: the shorter reshow delay when a tip was
    /// visible within the reshow window, otherwise the full initial delay.
    fn effective_delay(&self) -> Duration {
        super::timings::hover_delay()
    }

    /// Adopt `target` as the hovered tipped widget for this frame (or clear it),
    /// re-arming the hover timer on a target change.
    fn set_target(
        &mut self,
        target: Option<(Vec<usize>, String)>,
        owner: Option<Rect>,
        anchor: Option<Point>,
    ) {
        if let Some(a) = anchor {
            self.anchor = a;
        }
        match target {
            Some((path, text)) => {
                if self.target.as_deref() != Some(path.as_slice()) {
                    // Entered a different tipped widget: re-arm.
                    self.target = Some(path);
                    self.hover_started_at = Some(tooltip_now());
                    self.pending_delay = self.effective_delay();
                    self.suppressed = false;
                    if self.visible {
                        self.hide();
                    }
                    crate::animation::request_draw_after_tagged(
                        self.pending_delay,
                        "tooltip.controller.arm_hover",
                    );
                }
                self.text = text;
                self.owner = owner;
            }
            None => {
                self.owner = None;
                if self.target.is_some() {
                    self.target = None;
                    self.hover_started_at = None;
                    self.suppressed = false;
                    self.hide();
                }
            }
        }
    }

    fn should_show(&self) -> bool {
        if self.suppressed || self.pointer_down || self.target.is_none() {
            return false;
        }
        match self.hover_started_at {
            Some(started) => tooltip_now().saturating_duration_since(started) >= self.pending_delay,
            None => false,
        }
    }

    fn remaining_delay(&self) -> Option<Duration> {
        if self.target.is_none() || self.suppressed || self.pointer_down {
            return None;
        }
        let elapsed = tooltip_now().saturating_duration_since(self.hover_started_at?);
        Some(self.pending_delay.saturating_sub(elapsed))
    }

    fn hide(&mut self) {
        if self.visible {
            queue(TooltipEvent::Popped);
            crate::animation::request_draw_tagged("tooltip.controller.hide");
        }
        self.visible = false;
        self.tip_shown_at = None;
        self.last_rect = None;
        // A new show builds fresh host content, as C# creates a new widget.
        super::content::clear();
    }

    /// Advance the state machine; returns whether the tip is visible now.
    fn update_visibility(&mut self) -> bool {
        if self.visible {
            if let Some(shown) = self.tip_shown_at {
                let autopop = tooltip_timings().autopop;
                let elapsed = tooltip_now().saturating_duration_since(shown);
                if elapsed >= autopop {
                    self.hide();
                    self.suppressed = true;
                    return false;
                }
                crate::animation::request_draw_after_tagged(
                    autopop - elapsed,
                    "tooltip.controller.autopop_rearm",
                );
            }
        }

        if self.should_show() {
            if !self.visible {
                self.visible = true;
                self.tip_shown_at = Some(tooltip_now());
                queue(TooltipEvent::Shown(self.text.clone()));
                crate::animation::request_draw_tagged("tooltip.controller.show");
                crate::animation::request_draw_after_tagged(
                    tooltip_timings().autopop,
                    "tooltip.controller.autopop_arm",
                );
            }
            note_tooltip_visible();
            return true;
        }

        if self.visible {
            self.hide();
        } else if let Some(remaining) = self.remaining_delay() {
            if remaining.is_zero() {
                crate::animation::request_draw_tagged("tooltip.controller.remaining_zero");
            } else {
                crate::animation::request_draw_after_tagged(
                    remaining,
                    "tooltip.controller.remaining",
                );
            }
        }
        false
    }

    /// When visible, compute the placed panel rect (for tests) and submit the
    /// tip to the shared render queue so it paints in the global-overlay pass.
    fn submit(&mut self) {
        // A host content factory (C# `ToolTipManager.CreateToolTip`) draws
        // the tip as a widget sized by its own layout; see `super::content`.
        if super::content::has_content_factory() {
            self.submit_content();
            return;
        }
        // Host contract: a system font MUST be installed via
        // `font_settings::set_system_font` before a tip can paint (this library
        // ships no bundled fallback — see the module docs). Re-read live every
        // paint so a tip follows a mid-session font swap. When none is present
        // there is nothing to paint; keep the state machine state and bail.
        let Some(font) = crate::font_settings::current_system_font() else {
            self.last_rect = None;
            return;
        };
        // Split on `\n` exactly as the `Tooltip` wrapper does (shared
        // `text_to_lines`), so a multi-line tip never hands a newline to
        // `fill_text` and the panel is measured line by line.
        let lines = text_to_lines(self.text.as_str());
        let text_w = lines
            .iter()
            .map(|l| measure_advance(&font, &l.text, TOOLTIP_FONT_SIZE))
            .fold(0.0_f64, f64::max);
        let size = panel_size(text_w, lines.len());
        let viewport = current_tooltip_viewport();
        if viewport.width > 0.0 && viewport.height > 0.0 {
            let visible = crate::widget::visible_root_rect(viewport);
            self.last_rect = Some(self.place(size, visible));
        }
        submit_tooltip(TooltipRequest {
            font,
            lines,
            anchor: self.anchor,
            at_pointer: true,
        });
    }

    /// Where a tip panel of `size` goes under the current placement policy.
    fn place(&self, size: crate::geometry::Size, visible: Rect) -> Rect {
        match (tooltip_placement(), self.owner) {
            (TooltipPlacement::Widget, Some(owner)) => {
                place_on_widget(self.anchor, owner, size, visible)
            }
            _ => place_panel(self.anchor, size, visible, true),
        }
    }

    /// The factory path of [`Self::submit`]: build (or, after a text change,
    /// rebuild) the host's content widget, lay it out at the viewport, place
    /// a panel of its size with the same policy as text tips, and queue it
    /// for the tooltip drain. Without a viewport there is nothing to lay out
    /// into, so nothing paints this frame.
    fn submit_content(&mut self) {
        let viewport = current_tooltip_viewport();
        if viewport.width <= 0.0 || viewport.height <= 0.0 {
            self.last_rect = None;
            return;
        }
        let Some(size) = super::content::prepare(&self.text, viewport) else {
            self.last_rect = None;
            return;
        };
        let visible = crate::widget::visible_root_rect(viewport);
        let rect = self.place(size, visible);
        self.last_rect = Some(rect);
        super::content::submit(rect);
    }
}

/// Per-frame entry point called by the App's tooltip pass. `target` is the
/// deepest hovered widget carrying a tip (its index-path identity + text), or
/// `None` when nothing tipped is hovered. `anchor` is the pointer position
/// in root logical (unlifted) coords. Runs the state machine and, if a tip is visible, submits it.
pub(crate) fn drive(target: Option<(Vec<usize>, String)>, anchor: Option<Point>) {
    drive_with_owner(target, None, anchor);
}

/// [`drive`] with the root logical bounds of the widget supplying the tip,
/// for the [`TooltipPlacement::Widget`] policy.
pub(crate) fn drive_with_owner(
    target: Option<(Vec<usize>, String)>,
    owner: Option<Rect>,
    anchor: Option<Point>,
) {
    CONTROLLER.with(|c| {
        let mut c = c.borrow_mut();
        c.set_target(target, owner, anchor);
        if c.update_visibility() {
            c.submit();
        }
    });
    dispatch_pending();
}

// --- Per-frame resolution: widget tips + overlay (popup-row) tips ----------------

/// Tip candidates gathered during one `App::paint`, resolved by
/// [`finish_frame`]. Widget tips come from the hover path before the tree
/// paints; overlay tips are *offered* while it paints by surfaces that are not
/// widgets themselves — `PopupMenu` rows — and win, because those surfaces
/// float above the widget under the pointer.
#[derive(Default)]
struct FrameInputs {
    open: bool,
    widget: Option<(Vec<usize>, String)>,
    /// Root logical bounds of the widget behind `widget`.
    widget_owner: Option<Rect>,
    overlay: Option<(Vec<usize>, String)>,
    anchor: Option<Point>,
}

thread_local! {
    static FRAME: std::cell::RefCell<FrameInputs> =
        std::cell::RefCell::new(FrameInputs::default());
    /// The widget tip identity the last tooltip pass ([`begin_frame`]) saw,
    /// which [`note_hover_target`] compares a pointer move's against.
    static LAST_WIDGET_TARGET: std::cell::RefCell<Option<Vec<usize>>> =
        const { std::cell::RefCell::new(None) };
}

/// A pointer move found `identity` as the widget that would supply the tip
/// (`None`: no tipped widget under the pointer). When that differs from what
/// the last tooltip pass saw, ask for the frame that shows, hides or re-arms
/// the tip; see the module docs.
pub(crate) fn note_hover_target(identity: Option<&[usize]>) {
    let changed = LAST_WIDGET_TARGET.with(|t| t.borrow().as_deref() != identity);
    if changed {
        crate::animation::request_draw_tagged("tooltip.controller.hover_target_changed");
    }
}

/// Overlay identities start with this marker so they can never equal a
/// widget's child-index path (no widget has `usize::MAX` children).
const OVERLAY_IDENTITY_MARKER: usize = usize::MAX;

/// Start a frame: record the hovered widget's tip (if any) and the pointer,
/// and clear the overlay offers from the previous frame. Called by the App
/// before it paints the tree; [`finish_frame`] resolves after the paint.
/// `widget_owner` is the tipped widget's root logical bounds, when known.
pub(crate) fn begin_frame(
    widget_target: Option<(Vec<usize>, String)>,
    widget_owner: Option<Rect>,
    anchor: Option<Point>,
) {
    LAST_WIDGET_TARGET.with(|t| *t.borrow_mut() = widget_target.as_ref().map(|(id, _)| id.clone()));
    FRAME.with(|f| {
        *f.borrow_mut() = FrameInputs {
            open: true,
            widget: widget_target,
            widget_owner,
            overlay: None,
            anchor,
        };
    });
}

/// Offer an overlay surface's hovered tip for the current frame. `key`
/// identifies the hovered element within the surface (a popup row path);
/// moving to an element with a different key re-arms the hover delay. A later
/// offer in the same frame replaces an earlier one (it painted on top).
/// Outside an App frame (no [`begin_frame`]) this is a no-op.
pub(crate) fn offer_overlay_target(key: &[usize], text: &str) {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        if f.open {
            let mut identity = Vec::with_capacity(key.len() + 1);
            identity.push(OVERLAY_IDENTITY_MARKER);
            identity.extend_from_slice(key);
            f.overlay = Some((identity, text.to_string()));
        }
    });
}

/// Resolve the frame: drive the state machine with the overlay offer when
/// there is one, otherwise the widget tip. Called after the global-overlay
/// paint pass and before the final tooltip drain, so the tip it submits
/// paints this frame. A second call in the same frame is a no-op.
pub(crate) fn finish_frame() {
    let inputs = FRAME.with(|f| std::mem::take(&mut *f.borrow_mut()));
    if !inputs.open {
        return;
    }
    match inputs.overlay {
        Some(overlay) => drive(Some(overlay), inputs.anchor),
        None => drive_with_owner(inputs.widget, inputs.widget_owner, inputs.anchor),
    }
}

/// A press hides any visible tip and keeps it hidden until the pointer leaves
/// and re-enters a tipped widget (Windows press-hide behaviour).
pub(crate) fn on_pointer_down() {
    CONTROLLER.with(|c| {
        let mut c = c.borrow_mut();
        c.pointer_down = true;
        c.suppressed = true;
        c.hide();
    });
    dispatch_pending();
}

/// C# `ToolTipManager.Clear`: take down the tip, whether showing or merely
/// armed by the hover delay, and keep it down until the pointer moves onto
/// another tipped widget. For whatever opens over the window (menus,
/// popups): an armed tip would otherwise pop over it a moment later.
pub fn clear() {
    CONTROLLER.with(|c| {
        let mut c = c.borrow_mut();
        c.suppressed = true;
        c.hide();
    });
    dispatch_pending();
}

/// C# `ToolTipManager.CurrentText`: the visible tip's text, empty when no
/// tip shows.
pub fn current_text() -> String {
    visible_text().unwrap_or_default()
}

/// Release clears the held-button flag (re-showing still waits on re-entry
/// because `suppressed` stays set until the target changes).
pub(crate) fn on_pointer_up() {
    CONTROLLER.with(|c| c.borrow_mut().pointer_down = false);
}

/// The window lost activation: the held press ends as a release would, since
/// its release goes to whatever the user switched to (a native file box the
/// press opened) and never reaches the App. Without this every tip stays
/// down until the next click in the app. As after a release, the pressed
/// widget's tip still waits for the pointer to leave and re-enter.
pub(crate) fn on_window_deactivated() {
    on_pointer_up();
}

// --- Test / introspection hooks ------------------------------------------------

/// Whether a tip is currently visible.
#[doc(hidden)]
pub fn is_visible() -> bool {
    CONTROLLER.with(|c| c.borrow().visible)
}

/// The visible tip's text, or `None` when hidden.
#[doc(hidden)]
pub fn visible_text() -> Option<String> {
    CONTROLLER.with(|c| {
        let c = c.borrow();
        c.visible.then(|| c.text.clone())
    })
}

/// The visible tip's placed panel rect (root logical, unlifted coords), or
/// `None`.
#[doc(hidden)]
pub fn visible_rect() -> Option<Rect> {
    CONTROLLER.with(|c| c.borrow().last_rect)
}

/// Reset the controller to its initial state (tests: avoid leaking state across
/// cases on a reused harness thread).
#[doc(hidden)]
pub fn reset() {
    CONTROLLER.with(|c| *c.borrow_mut() = Controller::default());
    super::content::clear();
    dispatch_pending();
    FRAME.with(|f| *f.borrow_mut() = FrameInputs::default());
    LAST_WIDGET_TARGET.with(|t| *t.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw_ctx::DrawCtx;
    use crate::event::{Event, EventResult};
    use crate::geometry::{Rect, Size};
    use crate::layout_props::WidgetBase;
    use crate::text::Font;
    use crate::widget::{App, Widget};
    use std::sync::Arc;

    use super::super::timings::reset_tooltip_test_state;

    const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");

    /// Pin the tooltip clock and clear both the shared timing state and the
    /// controller so cases do not leak into one another; restores on drop.
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            reset_tooltip_test_state();
            reset();
            crate::font_settings::set_system_font(None);
        }
    }
    fn pin() -> Guard {
        reset_tooltip_test_state();
        reset();
        crate::clock::start_virtual();
        crate::font_settings::set_system_font(Some(Arc::new(
            Font::from_bytes(FONT_BYTES.to_vec()).expect("bundled font"),
        )));
        Guard
    }

    /// A leaf that fills whatever bounds it is given and carries a tip on its
    /// `WidgetBase`, so hovering anywhere in the viewport targets it.
    struct Tipped {
        bounds: Rect,
        children: Vec<Box<dyn Widget>>,
        base: WidgetBase,
    }
    impl Tipped {
        fn new(tip: &str) -> Self {
            Self {
                bounds: Rect::default(),
                children: Vec::new(),
                base: WidgetBase::new().with_tooltip(tip),
            }
        }
    }
    impl Widget for Tipped {
        fn bounds(&self) -> Rect {
            self.bounds
        }
        fn set_bounds(&mut self, b: Rect) {
            self.bounds = b;
        }
        fn children(&self) -> &[Box<dyn Widget>] {
            &self.children
        }
        fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
            &mut self.children
        }
        fn layout(&mut self, available: Size) -> Size {
            self.bounds = Rect::new(0.0, 0.0, available.width, available.height);
            available
        }
        fn paint(&mut self, _: &mut dyn DrawCtx) {}
        fn on_event(&mut self, _: &Event) -> EventResult {
            EventResult::Ignored
        }
        fn widget_base(&self) -> Option<&WidgetBase> {
            Some(&self.base)
        }
        fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
            Some(&mut self.base)
        }
    }

    /// Move the pointer to world `(wx, wy)` in an 800×600 viewport (scale 1).
    fn hover(app: &mut App, wx: f64, wy: f64) {
        app.on_mouse_move(wx, 600.0 - wy);
    }

    /// (a) Moving between two tipped widgets uses the reshow delay and never
    /// shows more than one tip: only the second widget's tip is live.
    #[test]
    fn moving_between_tipped_widgets_reshows_single_tip() {
        let _g = pin();
        let timings = tooltip_timings();
        let anchor = Some(Point::new(100.0, 100.0));

        // Enter A and show its tip, warming the reshow window.
        drive(Some((vec![0], "A".into())), anchor);
        crate::clock::advance(timings.initial_delay);
        drive(Some((vec![0], "A".into())), anchor);
        assert_eq!(visible_text().as_deref(), Some("A"));

        // Leave A (tip hides, window stays warm), then a short move to B.
        drive(None, anchor);
        assert!(!is_visible());
        crate::clock::advance(timings.reshow_delay);
        drive(Some((vec![1], "B".into())), anchor);
        assert!(
            !is_visible(),
            "B not shown until the (short) reshow delay elapses"
        );

        // After only the reshow delay — well short of a full initial delay — B's
        // tip appears, and it is the only tip.
        crate::clock::advance(timings.reshow_delay);
        drive(Some((vec![1], "B".into())), anchor);
        assert!(is_visible());
        assert_eq!(visible_text().as_deref(), Some("B"), "exactly one tip: B's");
    }

    /// (b) A visible tip re-renders with the CURRENT system font: swapping the
    /// crate-wide font mid-hover makes the very next paint submit the new face.
    /// Pins the "font read live every paint" contract the module docs promise —
    /// the controller must never cache the font it first painted with.
    #[test]
    fn visible_tip_follows_live_system_font_swap() {
        let _g = pin();
        let timings = tooltip_timings();
        let anchor = Some(Point::new(100.0, 100.0));

        // Two distinct fonts (same bytes) tell apart by Arc pointer identity.
        let font_a = Arc::new(Font::from_bytes(FONT_BYTES.to_vec()).expect("font a"));
        let font_b = Arc::new(Font::from_bytes(FONT_BYTES.to_vec()).expect("font b"));
        assert!(!Arc::ptr_eq(&font_a, &font_b));

        // Install A, hover, and let the tip appear: it submits with font A.
        crate::font_settings::set_system_font(Some(Arc::clone(&font_a)));
        drive(Some((vec![0], "Tip".into())), anchor);
        crate::clock::advance(timings.initial_delay);
        drive(Some((vec![0], "Tip".into())), anchor);
        assert!(is_visible(), "tip visible after the initial delay");
        let submitted_a =
            super::super::render::last_submitted_font().expect("tip submitted a request");
        assert!(
            Arc::ptr_eq(&submitted_a, &font_a),
            "tip first paints with the installed font A"
        );

        // Swap the system font live and paint again WITHOUT re-hovering: the
        // controller must re-read the font and submit B, not the cached A.
        crate::font_settings::set_system_font(Some(Arc::clone(&font_b)));
        drive(Some((vec![0], "Tip".into())), anchor);
        let submitted_b =
            super::super::render::last_submitted_font().expect("tip re-submitted after swap");
        assert!(
            Arc::ptr_eq(&submitted_b, &font_b),
            "still-visible tip re-renders with the NEW system font B"
        );
        assert!(
            !Arc::ptr_eq(&submitted_b, &font_a),
            "the swapped tip must not keep painting with the old font A"
        );
    }

    /// (c) A tipped widget hovered at the right viewport edge paints its tip
    /// fully inside the viewport safe area (edge clamping).
    #[test]
    fn tip_at_viewport_edge_stays_inside() {
        let _g = pin();
        let timings = tooltip_timings();
        let mut app = App::new(Box::new(Tipped::new("Increase indent")));
        let viewport = Size::new(800.0, 600.0);
        app.layout(viewport);

        // Hover hard against the right edge; the pointer-anchored panel would
        // overflow to the right if it were not clamped. The first pass arms the
        // hover timer; the tip shows on the pass after the initial delay.
        hover(&mut app, 798.0, 300.0);
        app.update_tooltips_for_test();
        crate::clock::advance(timings.initial_delay);
        app.update_tooltips_for_test();

        assert!(is_visible());
        let r = visible_rect().expect("visible tip has a placed rect");
        assert!(r.x >= 0.0, "left edge inside viewport: {r:?}");
        assert!(
            r.x + r.width <= viewport.width,
            "right edge inside viewport: {r:?}"
        );
        assert!(
            r.y >= 0.0 && r.y + r.height <= viewport.height,
            "vertically inside: {r:?}"
        );
    }

    /// Reactive-host regression for the scheduled-draw lost-wakeup fix. After
    /// the controller arms its hover delay in one tooltip pass, the deadline
    /// must surface through [`crate::animation::wants_draw`] on its own once it
    /// comes due — with no second explicit paint request. That is exactly the
    /// signal a reactive host needs to draw the frame that reveals the tip.
    ///
    /// The controller's `should_show` and `animation::request_draw_after` both
    /// read [`crate::clock`], so advancing the virtual clock past the delay
    /// moves the two machines together.
    #[test]
    fn armed_hover_delay_surfaces_through_wants_draw() {
        reset_tooltip_test_state();
        reset();
        super::super::timings::set_tooltip_timings(
            super::super::timings::TooltipTimings::from_initial_delay(Duration::from_millis(20)),
        );
        let _g = Guard;
        crate::clock::start_virtual();

        let mut app = App::new(Box::new(Tipped::new("Bold")));
        app.layout(Size::new(800.0, 600.0));

        hover(&mut app, 400.0, 300.0);
        // Simulate the start-of-frame clear, then run the tooltip pass that
        // arms the hover delay via `request_draw_after`.
        crate::animation::clear_draw_request();
        app.update_tooltips_for_test();

        assert!(
            crate::animation::peek_next_draw_deadline().is_some(),
            "the tooltip pass armed a scheduled draw for the hover delay"
        );
        assert!(
            !crate::animation::wants_draw(),
            "the hover delay has not elapsed yet, so no immediate draw"
        );

        crate::clock::advance(Duration::from_millis(20));

        assert!(
            crate::animation::wants_draw(),
            "once the hover delay is due, wants_draw() surfaces it so a \
             reactive host draws the frame that shows the tip"
        );
    }
}
