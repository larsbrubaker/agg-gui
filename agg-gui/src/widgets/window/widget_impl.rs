use super::access::TitleButton;
use super::*;
use crate::layout_props::clamp_to_limits;

impl Widget for Window {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "Window"
    }
    /// External identity for z-order persistence, inspector lookup, etc.
    fn id(&self) -> Option<&str> {
        Some(&self.title)
    }

    fn is_visible(&self) -> bool {
        self.requested_visible() || self.fade_out_active.get()
    }

    /// The inspector's `visible` row (C# `Visible = …`): shows or hides the
    /// window as [`Window::show`] / [`Window::hide`] do, keeping a wired
    /// `visible_cell` in step (it is what [`is_visible`](Self::is_visible)
    /// reads).  Hiding is not closing: `on_close` does not run.
    fn try_set_visible(&mut self, visible: bool) -> bool {
        self.set_requested_visible(visible);
        true
    }

    /// The window is the widget a press on its frame lands on: its title bar is
    /// not among its children, nor are its resize edges.
    fn keeps_focus_on_press(&self) -> bool {
        self.keeps_focus_on_press
    }

    /// Collapsed or closed windows should not keep the host loop awake.
    fn needs_draw(&self) -> bool {
        if !self.is_visible() || self.collapsed {
            return false;
        }
        self.children().iter().any(|c| c.needs_draw())
    }

    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        if !self.is_visible() || self.collapsed {
            return None;
        }
        let mut best: Option<web_time::Instant> = None;
        for c in self.children() {
            if let Some(t) = c.next_draw_deadline() {
                best = Some(match best {
                    Some(b) if b <= t => b,
                    _ => t,
                });
            }
        }
        best
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }
    fn min_size(&self) -> Size {
        self.base.min_size
    }
    fn max_size(&self) -> Size {
        self.base.max_size
    }

    fn properties(&self) -> Vec<(&'static str, String)> {
        vec![
            (
                "backbuffer_kind",
                if self.use_gl_backbuffer {
                    "GlFbo".to_string()
                } else {
                    "None".to_string()
                },
            ),
            ("backbuffer_dirty", self.backbuffer.dirty.to_string()),
            (
                "backbuffer_repaints",
                self.backbuffer.repaint_count.to_string(),
            ),
            (
                "backbuffer_composites",
                self.backbuffer.composite_count.to_string(),
            ),
            (
                "backbuffer_size",
                format!("{}x{}", self.backbuffer.width, self.backbuffer.height),
            ),
        ]
    }

    /// Pop this window to the top of the parent `Stack` when the
    /// false→true visibility edge fires (see `layout`).
    fn take_raise_request(&mut self) -> bool {
        let pending = self.raise_request.get();
        self.raise_request.set(false);
        pending
    }

    fn set_bounds(&mut self, b: Rect) {
        if let Some(ref cell) = self.reset_to {
            if let Some(new_b) = cell.get() {
                self.bounds = new_b;
                self.pre_collapse_h = new_b.height;
                self.collapsed = false;
                cell.set(None);
                return;
            }
        }
        if self.bounds.width == 0.0 || self.bounds.height == 0.0 {
            self.bounds = b;
            self.pre_collapse_h = b.height;
        }
    }

    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    fn backbuffer_spec(&mut self) -> BackbufferSpec {
        self.frame_visibility = None;
        if !self.use_gl_backbuffer && self.visibility_fps.is_none() {
            return BackbufferSpec::none();
        }
        if !self.is_visible() {
            let alpha = self.visibility_anim.value();
            if self.requested_visible() || alpha <= 0.001 {
                return BackbufferSpec::none();
            }
        }

        // Live-content windows self-invalidate every frame, except when
        // collapsed or hidden — no wasted work behind a folded title bar.
        if self.live_content && !self.collapsed && self.requested_visible() {
            self.backbuffer.invalidate();
        }

        let requested_visible = self.requested_visible();
        self.visibility_anim
            .set_target(if requested_visible { 1.0 } else { 0.0 });
        let alpha = self.tick_visibility();
        // The traversal probes the retained spec before falling back to a
        // transient layer. Reuse that exact alpha, including the final zero.
        if self.visibility_fps.is_some() {
            self.frame_visibility = Some(alpha);
        }
        if !requested_visible && alpha > 0.001 {
            self.fade_out_active.set(true);
        }
        if !requested_visible && alpha <= 0.001 {
            self.fade_out_active.set(false);
        }

        if !self.use_gl_backbuffer {
            return BackbufferSpec::none();
        }

        // Frameless windows draw no drop shadow, so they need no outset halo
        // around the FBO — a shadow-sized border would just waste texture and
        // offset the field from the pill it must sit exactly over.
        let (outset_left, outset_bottom, outset_right, outset_top) = if self.chrome {
            Self::layer_outsets()
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        let rounded_clip = if self.chrome {
            let r = self.panel_style.corner_radius;
            (r > 0.0).then_some(r)
        } else {
            Some(3.0)
        };
        BackbufferSpec {
            kind: BackbufferKind::GlFbo,
            cached: true,
            // The whole-window opacity rides on the retained layer's
            // composite alpha (see `opacity.rs`).
            alpha: alpha * self.backbuffer_opacity,
            outsets: Insets {
                left: outset_left,
                right: outset_right,
                top: outset_top,
                bottom: outset_bottom,
            },
            rounded_clip,
        }
    }

    fn backbuffer_state_mut(&mut self) -> Option<&mut BackbufferState> {
        Some(&mut self.backbuffer)
    }

    /// Applies [`Window::backbuffer_opacity`] where the retained backbuffer
    /// path is not taken (software ctx, or `with_gl_backbuffer(false)`).
    fn compositing_layer(&mut self) -> Option<crate::widget::CompositingLayer> {
        self.opacity_layer()
    }

    /// The hovered extra title-bar button's tip, else the window's own.
    fn tooltip_text(&self) -> Option<&str> {
        self.hovered_title_button_tip()
            .or(self.base.tooltip.as_deref())
    }

    /// Clip child painting to the content area (below the title bar).
    /// When collapsed bounds.height == TITLE_H so the content rect has zero height,
    /// preventing any child from drawing outside the visible title-bar strip.
    fn clip_children_rect(&self) -> Option<(f64, f64, f64, f64)> {
        if !self.is_visible() {
            return None;
        }
        let w = self.bounds.width;
        let content_h = (self.bounds.height - self.chrome_h()).max(0.0);
        // Clip to content area: y=0 (bottom) up to content_h, full width.
        Some((0.0, 0.0, w, content_h))
    }

    fn hit_test(&self, local_pos: Point) -> bool {
        if !self.requested_visible() {
            return false;
        }
        if self.drag_mode != DragMode::None {
            return true;
        }
        let b = self.bounds();
        local_pos.x >= 0.0
            && local_pos.x <= b.width
            && local_pos.y >= 0.0
            && local_pos.y <= b.height
    }

    /// A closing window is still painted while it fades out, but nothing in
    /// it can be used any more: keyboard focus leaves it (`App` drops focus
    /// in a blocked subtree) and Tab skips it. Its pointer input already
    /// passes through, because `hit_test` misses while it is not requested
    /// visible (agg-sharp `DemoWindowFadeTests`).
    fn blocks_child_interaction(&self) -> bool {
        !self.requested_visible()
    }

    fn claims_pointer_exclusively(&self, local_pos: Point) -> bool {
        self.requested_visible()
            && (self.drag_mode != DragMode::None || self.resize_dir(local_pos).is_some())
    }

    /// Opt-in modal windows (e.g. the floating colour-wheel picker dialog)
    /// grab all pointer/keyboard routing while visible.  The `App` walks to
    /// this subtree before normal hit-testing, so clicks over the window —
    /// including the chrome close button and any point that would otherwise
    /// fall through an ancestor whose bounds don't cover the window (the
    /// `Rebuilder`/`Stack` overlay slot) — are delivered here and never leak
    /// to widgets painted beneath.  Gated on `requested_visible()` so a closing
    /// dialog releases the modal grab in the same frame it hides, letting the
    /// captured press/release pair complete against this window.
    fn has_active_modal(&self) -> bool {
        self.modal && self.requested_visible()
    }

    fn modal_keeps_focus(&self) -> bool {
        true
    }

    fn layout(&mut self, available: Size) -> Size {
        // Pull runtime-driven flag cells (demo checkboxes → live window
        // behaviour). Read before anything else so this frame's collapse /
        // resize / auto-size / title decisions all see the current values.
        if let Some(ref cell) = self.resizable_cell {
            self.resizable = cell.get();
        }
        if let Some(ref cell) = self.auto_size_cell {
            self.auto_size = cell.get();
        }
        if let Some(ref cell) = self.collapsible_cell {
            self.collapsible = cell.get();
        }
        self.title_bar.set_collapsible(self.collapsible);
        // Turning collapsing off unfolds a folded window: with the chevron
        // gone nothing would be left to unfold it with (agg-sharp
        // `WindowWidget.Collapsible`).
        if !self.collapsible && self.collapsed {
            self.toggle_collapse();
        }
        if let Some(ref cell) = self.title_cell {
            let wanted = cell.borrow();
            if *wanted != *self.last_applied_title.borrow() {
                self.title_bar.set_title(&wanted);
                *self.last_applied_title.borrow_mut() = wanted.clone();
            }
        }

        // Drain the title-bar chevron's click flag — the chevron is a
        // real child widget that flips this `Rc<Cell<bool>>` when the
        // framework dispatches its MouseDown.  Acting on the flag here
        // (rather than in our own `on_event`) lets the child consume
        // the event normally instead of forcing the parent to manual
        // hit-test the chevron's coordinates.  Gate on `collapsible` so a
        // stale click can't fold a window whose affordance was just
        // disabled.
        if self.title_bar.take_chevron_click() && self.collapsible {
            self.press_title_button(TitleButton::Collapse);
        }
        // Rising-edge visibility detection requests a parent raise.
        let now_visible = self.requested_visible();
        // First-layout fit (visibility-cell-managed windows only):
        // a window restored as already-visible via `visible_cell` misses
        // the rising-edge branch below (last_visible was seeded to match
        // the cell), so without this its persisted bounds can land
        // outside the live viewport — the user sees the sidebar pill
        // highlighted but no window.  Gating on `visible_cell.is_some()`
        // keeps the auto-save invariant for plain `with_bounds(...)`
        // windows whose layout must never mutate persisted state.
        if now_visible && self.needs_initial_fit.get() && self.visible_cell.is_some() {
            self.fit_fully_to_canvas(available);
        }
        self.needs_initial_fit.set(false);
        if now_visible && !self.last_visible.get() {
            self.raise_request.set(true);
            if let Some(cb) = self.on_raised.as_mut() {
                cb(&self.title);
            }
            // Un-maximize on reopen.  Clicking a sidebar checkbox is "open
            // this window for use" — the user expects the window to come
            // up at its normal size, not still stretched to fill the canvas
            // from the last session's maximise.  Restore `pre_maximize_bounds`
            // which `toggle_maximize` saved when the user maximised.
            if self.maximized {
                self.bounds = self.pre_maximize_bounds;
                self.maximized = false;
            }
            self.fit_fully_to_canvas(available);
        }
        if now_visible {
            self.fade_out_active.set(false);
            self.visibility_anim.set_target(1.0);
        } else {
            self.visibility_anim.set_target(0.0);
            if self.tick_visibility() <= 0.001 {
                self.fade_out_active.set(false);
            }
        }
        self.last_visible.set(now_visible);

        if !self.is_visible() {
            return Size::new(self.bounds.width, self.bounds.height);
        }

        if self.maximized && available.width > 0.0 && available.height > 0.0 {
            self.bounds = snap(Rect::new(0.0, 0.0, available.width, available.height));
            self.pre_collapse_h = self.bounds.height;
        }

        // Auto-size: measure the child's preferred size, then adopt it as the
        // new window size (pinning the top edge — Y-up → adjust `bounds.y` so
        // the title bar stays put when the height changes).  Skip while
        // collapsed: the user toggled a fixed TITLE_H height.
        //
        // We cap the measurement request by `child.max_size()` when finite
        // (otherwise by the canvas size): flex containers return their given
        // `available.width` rather than an intrinsic natural width, so without
        // a cap we'd produce an infinite/canvas-wide window.  Callers wanting
        // a content-fitted window set `with_max_size(Size::new(w, f64::MAX))`
        // on their root widget.
        if self.auto_size && !self.collapsed && !self.maximized {
            if let Some(child) = self.children.first_mut() {
                let max_sz = child.max_size();
                // `Size::MAX` uses `f64::MAX / 2.0` as its sentinel so
                // widgets can add-without-overflow (see `geometry.rs`).
                // That value is *technically* finite, so a plain
                // `.is_finite()` check wrongly treats it as a real cap
                // and cascades an ~`f64::MAX/2` width down to wrapped
                // Labels, whose bounds then blow up LCD-backbuffer
                // allocators to hundreds of GB.  Guard with a sane
                // threshold: anything ≥ `CAP_SENTINEL` means "no cap,
                // fall back to viewport-provided bounds".
                const CAP_SENTINEL: f64 = 1.0e18;
                // WIDTH is PINNED to the current bounds.width (seeded
                // by `with_bounds` and preserved across frames).
                // Why: wrapping Labels inside the content claim their
                // full available width — if we pass the viewport
                // width here, the window grows to the canvas on the
                // first frame and never shrinks back.  egui's
                // equivalent is `default_width`, which also pins.
                let cap_w = self.bounds.width.max(MIN_W);
                let cap_h = if max_sz.height.is_finite() && max_sz.height < CAP_SENTINEL {
                    max_sz.height
                } else {
                    available.height.max(MIN_H)
                };
                let pref = child.layout(Size::new(cap_w, cap_h));
                // Auto-size follows content in BOTH directions — so
                // the window can also shrink back down when the
                // inner Resize (or any other sizing widget) narrows.
                // Lower bound: `MIN_W`.  Upper bound: the parent-
                // provided `available.width` (main_area / canvas).
                // Matches egui where auto_sized tracks content size
                // symmetrically.
                let new_w = pref.width.max(MIN_W).min(available.width.max(MIN_W));
                // Floor at the title bar alone, not `MIN_H` (the floor of
                // a user resize): the height fits the content exactly, so
                // a short content leaves no empty band (agg-sharp
                // `WindowWidget.AutoSize`).
                let new_h = (pref.height + TITLE_H).min(cap_h + TITLE_H).max(TITLE_H);
                let top = self.bounds.y + self.bounds.height;
                self.bounds.width = new_w;
                self.bounds.height = new_h;
                self.bounds.y = top - new_h;
                self.pre_collapse_h = new_h;
            }
        }

        // ── Tight-fit pre-pass ───────────────────────────────────
        //
        // When `with_tight_content_fit(true)` is set (and we're not
        // already in the auto_size block above, which handles both
        // axes), ask the content tree what minimum height it needs
        // at our current width and SNAP `bounds.height` to that.
        //
        // Uses `Widget::measure_min_height` rather than `layout` so
        // the result is independent of flex distribution — a
        // flex-fill widget like `TextArea` reports its true wrapped-
        // content height through `measure_min_height` even though
        // its `layout` returns the full slot.  This is what makes
        // egui's "no scroll, no clip, no whitespace" contract work
        // for windows whose content includes a flex-fill child.
        if self.tight_content_fit && !self.auto_size && !self.collapsed && !self.maximized {
            if let Some(child) = self.children.first() {
                let needed = child.measure_min_height(self.bounds.width);
                let top = self.bounds.y + self.bounds.height;
                // Never past the bottom of the canvas (y = 0): on a short
                // screen, a phone, the window ends there and its content's
                // ScrollView scrolls, instead of the window running off the
                // bottom where nothing can reach it.
                let new_h = (needed + TITLE_H).max(MIN_H).min(top.max(MIN_H));
                self.bounds.height = new_h;
                self.bounds.y = top - new_h;
                self.last_content_natural_h.set(needed);
            }
        }

        // When collapsed, bounds.height == TITLE_H (set during toggle).
        // Frameless windows reserve no title strip, so content fills bounds.
        let content_h = (self.bounds.height - self.chrome_h()).max(0.0);

        if let Some(child) = self.children.first_mut() {
            if !self.collapsed {
                let desired = child.layout(Size::new(self.bounds.width, content_h));
                let child_h = if child.v_anchor().is_stretch() {
                    content_h
                } else {
                    clamp_to_limits(
                        desired.height,
                        child.min_size().height,
                        child.max_size().height.min(content_h),
                    )
                };
                let child_y = if child.v_anchor().contains(VAnchor::BOTTOM) {
                    0.0
                } else if child.v_anchor().contains(VAnchor::CENTER) {
                    ((content_h - child_h) * 0.5).max(0.0)
                } else {
                    (content_h - child_h).max(0.0)
                };
                if (child_h - content_h).abs() > f64::EPSILON {
                    child.layout(Size::new(self.bounds.width, child_h));
                }
                child.set_bounds(Rect::new(0.0, child_y, self.bounds.width, child_h));
            }
            // When collapsed the child keeps its last bounds but is not visible
            // because hit_test returns false for the content area.
        }

        // Cache the child's required height via `measure_min_height`
        // so `apply_resize` and the tight-fit floor see a current
        // value EVEN when the content's `layout` returns the slot
        // size (the flex-fill case).  `Widget::measure_min_height`
        // walks the content tree and returns the actual content
        // requirement at the supplied width.
        if (self.tight_content_fit || self.floor_content_height) && !self.collapsed {
            if let Some(child) = self.children.first() {
                self.last_content_natural_h
                    .set(child.measure_min_height(self.bounds.width));
            }
        }

        // Position the title-bar strip at the top of the window and
        // give it a layout pass so the title label knows its size.
        let tb_y = self.bounds.height - TITLE_H;
        self.title_bar
            .set_bounds(Rect::new(0.0, tb_y, self.bounds.width, TITLE_H));
        self.title_bar.layout(Size::new(self.bounds.width, TITLE_H));

        // Record the canvas size — used by drag / resize / collapse clamp
        // paths that fire on USER ACTION.  We deliberately do NOT clamp
        // passively at layout time: platforms fire a Resized event with a
        // transient smaller size during fullscreen/maximize EXIT (Windows
        // notably), and if we clamped on shrink the auto-save would persist
        // those transient clamped bounds — the "all windows pushed down to
        // the same Y on next startup" bug.  Clamping only on user actions
        // (dragging a window, resize-handle, collapse toggle) keeps saved
        // state pinned to what the user actually chose.
        //
        // If a later OS shrink genuinely leaves a window's title bar out of
        // reach, the user can drag it back, use "Organize windows" to
        // retile, or a dedicated "reset positions" command.
        self.canvas_size = available;
        if let Some(ref cell) = self.position_cell {
            // When maximised, persist the UNDERLYING pre-maximise bounds,
            // not the stretched-to-canvas ones.  The maximized flag itself is
            // persisted separately so reloads restore the interaction state
            // without losing the user's last normal-size bounds.
            let save_bounds = if self.maximized {
                self.pre_maximize_bounds
            } else {
                self.bounds
            };
            cell.set(save_bounds);
        }
        if let Some(ref cell) = self.maximized_cell {
            cell.set(self.maximized);
        }

        // Snap-layout registration — every laid-out window declares
        // itself as a snap target so peers dragging nearby can pull
        // toward its edges.  Hidden / maximised windows opt out via
        // `Snappable::is_snap_target` and are removed from the
        // thread-local registry so their stale bounds don't yank
        // anyone around.
        {
            use crate::snap::Snappable;
            if self.is_snap_target() {
                // Register in canvas-absolute space so peers (whose bounds are
                // canvas-absolute) snap against our TRUE on-screen edges. A
                // nested modal dialog's `bounds` are slot-local; lift them by the
                // cached slot offset (zero for a top-level window). The offset is
                // captured at modal-paint time and is at worst one frame stale.
                let (ox, oy) = self.world_offset.get();
                let abs = Rect::new(
                    self.bounds.x + ox,
                    self.bounds.y + oy,
                    self.bounds.width,
                    self.bounds.height,
                );
                crate::snap::register_target(self.snap_id, abs);
            } else {
                crate::snap::unregister_target(self.snap_id);
            }
        }

        Size::new(self.bounds.width, self.bounds.height)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        super::paint::paint_window(self, ctx);
    }

    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        super::paint::paint_overlay(self, ctx);
    }

    fn finish_paint(&mut self, ctx: &mut dyn DrawCtx) {
        super::paint::finish_paint(self, ctx);
    }

    /// Modal windows paint via the global-overlay pass (see
    /// [`paint_global_overlay`](Self::paint_global_overlay)) so an ancestor's
    /// clip — a scrolled container, the host window's content region — can't
    /// truncate the dialog. Non-modal windows keep the ordinary inline paint.
    fn defer_paint_to_overlay(&self) -> bool {
        self.modal
    }

    /// Paint a modal window during the clip-free global overlay walk. The walk
    /// has already translated `ctx` to this window's local origin without
    /// pushing any ancestor clip, so re-entering the normal paint path here via
    /// [`paint_subtree_forced`] renders the whole dialog (chrome + content)
    /// above and outside everything that would otherwise clip it. We first
    /// clamp the window into the viewport so it can't open partially off-screen.
    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        if !self.modal || !self.is_visible() {
            return;
        }
        let (dx, dy) = super::paint::clamp_modal_into_viewport(self, ctx);
        ctx.save();
        if dx != 0.0 || dy != 0.0 {
            ctx.translate(dx, dy);
        }
        crate::widget::paint_subtree_forced(self, ctx);
        ctx.restore();
    }

    fn access_node(&self) -> Option<crate::access::AccessNode> {
        Some(self.describe_access())
    }
    fn perform_access_action(
        &mut self,
        action: &crate::access::AccessAction,
        part: Option<u64>,
    ) -> bool {
        self.run_access_action(action, part)
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        super::events::on_event(self, event)
    }
}
