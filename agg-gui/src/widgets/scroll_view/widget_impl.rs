use super::*;

impl Widget for ScrollView {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "ScrollView"
    }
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

    fn needs_draw(&self) -> bool {
        if !self.is_visible() {
            return false;
        }
        self.scrollbar_animation_active()
            || self.fling.is_some()
            || self.painted_style_epoch.get() != current_scroll_style_epoch()
            || self.children().iter().any(|c| c.needs_draw())
    }

    /// Absorb part of a keyboard-driven "lift content upward by N
    /// pixels" request from `App::ensure_focused_visible_above_keyboard`.
    ///
    /// In Y-up screen space, increasing `v.offset` by `D` shifts this
    /// scroll view's child upward by `D` pixels (see the formula
    /// `child_y = height - content + offset` in `place_child`, which moves
    /// the child at once).  We clamp by
    /// the remaining slack so we never scroll past the bottom of the
    /// content, and a negative `amount` reverses (used to release
    /// the auto-scroll when focus leaves the text field).
    fn try_scroll_to_lift(&mut self, amount: f64) -> f64 {
        if !self.v.enabled || amount.abs() < 0.5 {
            return 0.0;
        }
        let (_, vh) = self.viewport();
        let max = self.v.max_scroll(vh);
        let before = self.v.offset;
        let target = (before + amount).clamp(0.0, max);
        let applied = target - before;
        if applied.abs() < 0.5 {
            return 0.0;
        }
        self.stop_fling();
        self.v.offset = target;
        self.publish_offsets();
        crate::animation::request_draw();
        applied
    }

    /// The vertical viewport is the top `vh` of the widget (a Solid
    /// horizontal bar takes the bottom); raising `v.offset` raises the content.
    fn scroll_rect_into_view(&mut self, rect: Rect) -> bool {
        if !self.v.enabled {
            return false;
        }
        let (_, vh) = self.viewport();
        let top = self.bounds.height;
        let offset =
            crate::widgets::scrollbar::minimum_scroll_to_show(self.v.offset, top - vh, top, rect);
        let target = offset.clamp(0.0, self.v.max_scroll(vh));
        if target != self.v.offset {
            self.stop_fling();
            self.v.offset = target;
            self.publish_offsets();
            crate::animation::request_draw();
        }
        true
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

    /// Report the *content's* required height, so an ancestor
    /// [`Window::with_tight_content_fit`](crate::widgets::Window::with_tight_content_fit)
    /// can size itself to fully contain the scroll content — no overflow,
    /// hence no visible scrollbar — while the `ScrollView` stays in the tree
    /// to absorb keyboard-driven lifts (see
    /// [`try_scroll_to_lift`](Self::try_scroll_to_lift)).
    ///
    /// A vertical-only view pins its child to the viewport width at layout
    /// time; with overlay (Floating) bars — and Solid bars while the content
    /// fits — no gutter is reserved, so measuring at the full width matches
    /// the height the content lays out to once the window has hugged it.
    fn measure_min_height(&self, available_w: f64) -> f64 {
        self.children
            .first()
            .map(|c| c.measure_min_height(available_w))
            .unwrap_or(self.base.min_size.height)
    }

    fn hit_test(&self, local_pos: Point) -> bool {
        if self.v.dragging || self.h.dragging || self.middle_dragging {
            return true;
        }
        let b = self.bounds();
        local_pos.x >= 0.0
            && local_pos.x <= b.width
            && local_pos.y >= 0.0
            && local_pos.y <= b.height
    }

    fn claims_pointer_exclusively(&self, local_pos: Point) -> bool {
        if self.v.dragging || self.h.dragging || self.middle_dragging {
            return true;
        }
        let (vw, vh) = self.viewport();
        let on_bar = (self.v.can_scroll(vh) && self.pos_in_v_hover(local_pos))
            || (self.h.can_scroll(vw) && self.pos_in_h_hover(local_pos));
        self.bar_focus.note_hit(on_bar)
    }

    fn keeps_focus_on_press(&self) -> bool {
        self.bar_focus.keeps_focus()
    }

    fn layout(&mut self, available: Size) -> Size {
        // Pull live state from external cells first. A fling publishes
        // every step to the cells, so a cell that no longer holds the offset
        // was set from outside: a programmatic scroll, which stops the fling.
        let before = (self.v.offset, self.h.offset);
        if let Some(c) = &self.offset_cell {
            self.v.offset = c.get();
        }
        if let Some(c) = &self.h_offset_cell {
            self.h.offset = c.get();
        }
        if (self.v.offset, self.h.offset) != before {
            self.stop_fling();
        }
        if let Some(c) = &self.visibility_cell {
            self.bar_visibility = c.get();
        } else if !self.visibility_explicit {
            self.bar_visibility = current_scroll_visibility();
        }
        if let Some(c) = &self.style_cell {
            self.style = c.get();
        } else if !self.style_explicit {
            // No explicit override → follow the global scroll-bar style so
            // the Appearance demo restyles every `ScrollView` in the app.
            self.style = current_scroll_style();
        }

        self.bounds = Rect::new(0.0, 0.0, available.width, available.height);

        // For horizontal scrolling, content width is unconstrained (the child
        // may return a width larger than our viewport).  For vertical-only, we
        // pin child to the viewport width so wrapping widgets behave.
        //
        // The viewport width depends on whether a Solid vertical bar shows,
        // which depends on the content height just measured — and the guess
        // below comes from the previous layout's content (none at all on the
        // first). When measuring changes the reserve, lay the child out again
        // at the new width so this pass is already right. Narrower content
        // only grows taller, so the bar settles on the second pass; the third
        // is a bound, never an unbounded loop.
        let mut vw_guess = self.viewport().0;
        for _ in 0..3 {
            self.layout_content(vw_guess);
            let vw_now = self.viewport().0;
            if self.h.enabled || vw_now == vw_guess {
                break;
            }
            vw_guess = vw_now;
        }

        // Re-query viewport now that content dimensions are known (Solid bars
        // may reserve different space once we know overflow).
        let (vw, vh) = self.viewport();

        // A flick's throw moves on against the content just measured, and a
        // descendant's drag held at an edge scrolls toward it.
        self.step_fling(vw, vh);
        self.step_edge_scroll(vw, vh);

        if self.stick_to_bottom && self.was_at_bottom {
            self.v.offset = self.v.max_scroll(vh);
        }
        self.clamp_offsets();
        self.was_at_bottom = self.v.at_end(vh);

        // Publish offsets / max / viewport.
        if let Some(c) = &self.offset_cell {
            c.set(self.v.offset);
        }
        if let Some(c) = &self.max_scroll_cell {
            c.set(self.v.max_scroll(vh));
        }
        if let Some(c) = &self.h_offset_cell {
            c.set(self.h.offset);
        }
        if let Some(c) = &self.h_max_scroll_cell {
            c.set(self.h.max_scroll(vw));
        }
        if let Some(c) = &self.viewport_cell {
            // Content-space viewport rect in Y-UP content coords:
            //   x = h_offset  (left edge of visible region)
            //   y = (v_content_height - vh - v_offset) if inverting, but we
            //       expose TOP-DOWN coords for easier row math: y = v_offset.
            // We output a rect where (x, y) is the TOP-LEFT of visible content
            // in a conventional top-down space, and (width, height) = viewport.
            c.set(Rect::new(self.h.offset, self.v.offset, vw, vh));
        }

        // Position child inside the widget.
        self.place_child();

        // A changed offset is a scroll: tell the subtree, so an unclipped
        // overlay tied to a child's position (a caret suggestion list) can
        // close rather than float over unrelated content.
        let offsets = (self.v.offset, self.h.offset);
        if self.laid_out_offsets.is_some_and(|o| o != offsets)
            && crate::widgets::text_suggestion::any_list_open()
        {
            if let Some(child) = self.children.first_mut() {
                notify_ancestor_scrolled(child.as_mut());
            }
        }
        self.laid_out_offsets = Some(offsets);

        available
    }

    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}

    fn clip_children_rect(&self) -> Option<(f64, f64, f64, f64)> {
        // Clip children to the VIEWPORT so the content never overpaints the
        // scrollbar gutter or the edge guards.
        let (vw, vh) = self.viewport();
        Some((0.0, self.bounds.height - vh, vw, vh))
    }

    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        self.painted_style_epoch.set(current_scroll_style_epoch());

        // ── Fade gradient under the scrollbars ──
        //
        // egui paints the fade after content but before the bars, so the
        // fade hints clipped content without dimming the scrollbar itself.
        if self.style.fade_strength > 0.001 && self.style.fade_size > 0.5 {
            self.paint_fade(ctx);
        }

        // ── Vertical bar ──
        let (_, vh) = self.viewport();
        let v_geom = self.v_scrollbar_geometry();
        if let Some(bar) = self
            .v
            .prepare_paint(vh, self.style, self.bar_visibility, v_geom)
        {
            paint_prepared_scrollbar(ctx, bar);
        }

        // ── Horizontal bar ──
        let (vw, _) = self.viewport();
        let h_geom = self.h_scrollbar_geometry();
        if let Some(bar) = self
            .h
            .prepare_paint(vw, self.style, self.bar_visibility, h_geom)
        {
            paint_prepared_scrollbar(ctx, bar);
        }
    }

    /// Pointer events on their way to the content tell the edge auto-scroll
    /// where the pointer is (`edge_scroll.rs`); they are never taken here.
    fn preview_event(&mut self, event: &Event) -> EventResult {
        self.note_edge_pointer(event);
        EventResult::Ignored
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            // ── Mouse wheel ───────────────────────────────────────────────────
            Event::MouseWheel {
                delta_y,
                delta_x,
                modifiers,
                ..
            } => {
                // The wheel takes over from a flick's throw.
                self.stop_fling();
                // Shift turns a wheel sideways, where the view scrolls
                // horizontally and something is off the sides (otherwise the
                // wheel scrolls as it always did): agg-sharp's
                // `ScrollableWidget.OnMouseWheel`. Wheel down (negative)
                // moves the view right, as it moves the view down.
                let (vw, _) = self.viewport();
                let sideways =
                    self.h.enabled && *delta_x == 0.0 && modifiers.shift && self.h.overflows(vw);
                let (delta_x, delta_y) = if sideways {
                    (delta_y, &0.0)
                } else {
                    (delta_x, delta_y)
                };
                // Convention: positive delta_y = user wants to see
                // content ABOVE = DECREASE offset (offset 0 = top of
                // content). Same sign for horizontal.
                //
                // As agg-sharp's `ScrollableWidget.OnMouseWheel`, an axis is
                // taken only if it actually moved the content: at either end
                // of the travel (or with nothing hidden on that axis) it is
                // left for an ancestor that may still have somewhere to go.
                self.clamp_offsets();
                let (old_v, old_h) = (self.v.offset, self.h.offset);
                if self.v.enabled {
                    self.v.offset -= delta_y * crate::wheel::PIXELS_PER_NOTCH;
                }
                if self.h.enabled {
                    self.h.offset -= delta_x * crate::wheel::PIXELS_PER_NOTCH;
                }
                self.clamp_offsets();
                let used_y = *delta_y != 0.0 && self.v.offset != old_v;
                let used_x = *delta_x != 0.0 && self.h.offset != old_h;
                let (_, vh) = self.viewport();
                self.was_at_bottom = self.v.at_end(vh);
                self.publish_offsets();
                if !used_x && !used_y {
                    return EventResult::Ignored;
                }
                crate::animation::request_draw();
                if (used_y || *delta_y == 0.0) && (used_x || *delta_x == 0.0) {
                    EventResult::Consumed
                } else {
                    // A shifted wheel's horizontal travel is the event's
                    // vertical axis.
                    let (take_x, take_y) = if sideways {
                        (false, used_x)
                    } else {
                        (used_x, used_y)
                    };
                    crate::wheel_axes::take_wheel_axes(take_x, take_y);
                    EventResult::Ignored
                }
            }

            // ── Mouse move ────────────────────────────────────────────────────
            Event::MouseLeave => {
                self.v.clear_hover();
                self.h.clear_hover();
                EventResult::Ignored
            }
            Event::MouseMove { pos } => {
                if self.middle_dragging {
                    let world = crate::widget::current_mouse_world().unwrap_or(*pos);
                    let dx = world.x - self.middle_start_world.x;
                    let dy = world.y - self.middle_start_world.y;
                    if self.v.touch_panning {
                        self.track_pan(world);
                    }
                    if self.h.enabled {
                        self.h.offset = self.middle_start_h_offset - dx;
                    }
                    if self.v.enabled {
                        self.v.offset = self.middle_start_v_offset + dy;
                    }
                    self.clamp_offsets();
                    let (_, vh) = self.viewport();
                    self.was_at_bottom = self.v.at_end(vh);
                    self.publish_offsets();
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }

                let (vw, vh) = self.viewport();
                let v_scroll = self.v.can_scroll(vh);
                let h_scroll = self.h.can_scroll(vw);
                let v_hover_changed =
                    self.v
                        .update_hover(*pos, vh, self.style, self.v_scrollbar_geometry());
                let h_hover_changed =
                    self.h
                        .update_hover(*pos, vw, self.style, self.h_scrollbar_geometry());
                if (v_scroll && v_hover_changed) || (h_scroll && h_hover_changed) {
                    crate::animation::request_draw();
                }

                if self.v.dragging {
                    if self
                        .v
                        .drag_to(*pos, vh, self.style, self.v_scrollbar_geometry())
                    {
                        self.was_at_bottom = self.v.at_end(vh);
                        self.publish_offsets();
                        crate::animation::request_draw();
                    }
                    return EventResult::Consumed;
                }
                if self.h.dragging {
                    if self
                        .h
                        .drag_to(*pos, vw, self.style, self.h_scrollbar_geometry())
                    {
                        self.publish_offsets();
                        crate::animation::request_draw();
                    }
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }

            // ── Mouse down ────────────────────────────────────────────────────
            Event::MouseDown {
                pos,
                button: MouseButton::Middle,
                ..
            } => {
                let (vw, vh) = self.viewport();
                let v_scroll = self.v.can_scroll(vh);
                let h_scroll = self.h.can_scroll(vw);
                let touch = crate::touch_emulation::touch_pan_travel();
                if let Some(travel) = touch {
                    if !self.touch_can_pan(*pos, travel, v_scroll, h_scroll) {
                        return EventResult::Ignored;
                    }
                }
                if v_scroll || h_scroll {
                    // A new pan starts from where a throw has got to.
                    self.stop_fling();
                    self.velocity.clear();
                    self.v.touch_panning = touch.is_some();
                    self.h.touch_panning = touch.is_some();
                    self.middle_dragging = true;
                    self.middle_start_world = crate::widget::current_mouse_world().unwrap_or(*pos);
                    self.middle_start_v_offset = self.v.offset;
                    self.middle_start_h_offset = self.h.offset;
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }

            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                // A press on the view (its bar, or a mouse click) stops a
                // flick's throw.
                self.stop_fling();
                let (vw, vh) = self.viewport();
                let v_scroll = self.v.can_scroll(vh);
                let h_scroll = self.h.can_scroll(vw);

                if v_scroll && self.pos_in_v_hover(*pos) {
                    if self
                        .v
                        .begin_drag(*pos, vh, self.style, self.v_scrollbar_geometry())
                    {
                        // No tick: thumb grab has no visible effect until
                        // the cursor actually moves.
                    } else if self
                        .v
                        .page_at(*pos, vh, self.style, self.v_scrollbar_geometry())
                    {
                        self.publish_offsets();
                        // Offset changed — visible scroll.
                        crate::animation::request_draw();
                    }
                    return EventResult::Consumed;
                }
                if h_scroll && self.pos_in_h_hover(*pos) {
                    if self
                        .h
                        .begin_drag(*pos, vw, self.style, self.h_scrollbar_geometry())
                    {
                        // No tick — see v-axis thumb grab comment above.
                    } else if self.page_sideways(*pos) {
                        self.publish_offsets();
                        crate::animation::request_draw();
                    }
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }

            // ── Capture lost ──────────────────────────────────────────────────
            // The press ended without a release (the window lost activation
            // mid-drag): a thumb or middle-button drag ends at the offset it
            // reached, as if released there.
            Event::MouseCaptureLost => {
                let was = self.v.dragging || self.h.dragging || self.middle_dragging;
                self.v.dragging = false;
                self.h.dragging = false;
                self.middle_dragging = false;
                self.v.touch_panning = false;
                self.h.touch_panning = false;
                self.velocity.clear();
                if was {
                    crate::animation::request_draw();
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }

            // ── Mouse up ──────────────────────────────────────────────────────
            Event::MouseUp { pos, button, .. } => {
                // A touch pan whose finger lifts (not a second finger landing,
                // not a cancel) may throw the content on.
                let thrown = *button == MouseButton::Middle
                    && self.middle_dragging
                    && self.v.touch_panning
                    && crate::touch_emulation::fling::lift_may_fling();
                let was = self.v.dragging
                    || self.h.dragging
                    || (*button == MouseButton::Middle && self.middle_dragging);
                self.v.dragging = false;
                self.h.dragging = false;
                if *button == MouseButton::Middle {
                    self.middle_dragging = false;
                    self.v.touch_panning = false;
                    self.h.touch_panning = false;
                    if thrown {
                        let world = crate::widget::current_mouse_world().unwrap_or(*pos);
                        self.start_fling(Point::new(world.x - pos.x, world.y - pos.y));
                    }
                    self.velocity.clear();
                }
                if was {
                    crate::animation::request_draw();
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }

            _ => EventResult::Ignored,
        }
    }

    /// Surface the per-axis offsets and the maximum scroll distance as
    /// inspector / test properties.  Tests use these to verify that a
    /// shrunken viewport actually exposes scrollable overflow.
    fn properties(&self) -> Vec<(&'static str, String)> {
        let (vw, vh) = self.viewport();
        vec![
            ("v_enabled", self.v.enabled.to_string()),
            ("h_enabled", self.h.enabled.to_string()),
            ("bar_visibility", format!("{:?}", self.bar_visibility)),
            ("v_offset", format!("{:.1}", self.v.offset)),
            ("h_offset", format!("{:.1}", self.h.offset)),
            ("max_scroll", format!("{:.1}", self.v.max_scroll(vh))),
            ("h_max_scroll", format!("{:.1}", self.h.max_scroll(vw))),
            ("v_content", format!("{:.1}", self.v.content)),
            ("h_content", format!("{:.1}", self.h.content)),
        ]
    }
}

impl ScrollView {
    /// Measure the content child with the viewport width `vw` (unbounded
    /// when horizontal scrolling is on) and record its size as the content.
    fn layout_content(&mut self, vw: f64) {
        let child_in_w = if self.h.enabled { f64::MAX / 2.0 } else { vw };
        let child_in_h = f64::MAX / 2.0;
        let h_enabled = self.h.enabled;
        if let Some(child) = self.children.first_mut() {
            let natural = child.layout(Size::new(child_in_w, child_in_h));
            self.v.content = natural.height;
            self.h.content = if h_enabled { natural.width } else { vw };
            // Content that places its children from the top (or right) of
            // the unbounded measuring size — a top-anchored `FlexColumn`, a
            // vertical `MenuBar` — leaves them near 1e308.  Lay it out again
            // at the measured size it is about to be given.  Only when a
            // direct child actually lies outside that box, so ordinary
            // natural-anchored content keeps its single layout pass.
            let measured = Size::new(self.h.content, self.v.content);
            if children_outside(child.as_ref(), measured) {
                child.layout(measured);
            }
        }
    }

    /// Paint a gradient fade at the scroll-axis edges using thin horizontal or
    /// vertical strips with linearly interpolated alpha.  The strip closest to
    /// the clip edge is most opaque; the strip furthest inside the viewport is
    /// transparent — giving a smooth dissolve into the surrounding background.
    fn paint_fade(&self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        // Default to window_fill (correct only when the ScrollView sits
        // directly on a window).  Callers placing the view on a panel
        // / coloured container MUST pass `with_fade_color(...)` to
        // match the ancestor background — otherwise the fade looks
        // like a bright halo of the wrong colour.  See the doc-comment
        // on `ScrollView::with_fade_color`.
        let c = self.fade_color.unwrap_or(v.window_fill);
        let (vw, vh) = self.viewport();
        let strength = self.style.fade_strength.clamp(0.0, 1.0) as f32;
        let size = self.style.fade_size.max(0.0);
        let max_a = strength;

        // Fade appears only near edges where content is clipped.
        let edges = self.faded_edges();
        if self.v.enabled {
            if edges.top {
                // Top edge (Y-up: high Y).  Gradient transparent→opaque going up.
                Self::fill_v_gradient(
                    ctx,
                    c,
                    max_a,
                    0.0,
                    self.bounds.height - size,
                    vw,
                    size,
                    false,
                );
            }
            if edges.bottom {
                // Bottom edge.  Gradient transparent→opaque going down.
                let y_bottom = self.bounds.height - vh;
                Self::fill_v_gradient(ctx, c, max_a, 0.0, y_bottom, vw, size, true);
            }
        }
        if self.h.enabled {
            let [(left, left_size), (right, right_size)] = self.side_fades(size);
            if edges.left {
                // Left edge.  Gradient transparent→opaque going left.
                let y = self.bounds.height - vh;
                Self::fill_h_gradient(ctx, c, max_a, left, y, left_size, vh, true);
            }
            if edges.right {
                // Right edge.  Gradient transparent→opaque going right.
                Self::fill_h_gradient(
                    ctx,
                    c,
                    max_a,
                    right,
                    self.bounds.height - vh,
                    right_size,
                    vh,
                    false,
                );
            }
        }
    }

    /// Draw a vertical gradient rect using `STEPS` thin strips.
    ///
    /// When `opaque_at_bottom` is `true` the gradient runs opaque→transparent
    /// bottom-to-top (bottom edge fade); when `false` it runs
    /// transparent→opaque bottom-to-top (top edge fade).
    ///
    /// `ComboBox`'s open list fades with it too (`combo_box/popup_paint.rs`).
    // Each argument is a distinct drawing/geometry input; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn fill_v_gradient(
        ctx: &mut dyn DrawCtx,
        c: Color,
        max_alpha: f32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        opaque_at_bottom: bool,
    ) {
        const STEPS: usize = 64;
        let strip_h = h / STEPS as f64;
        for i in 0..STEPS {
            // t = 0 at the transparent end, 1 at the opaque end.
            let t = (i as f32 + 0.5) / STEPS as f32;
            let a = if opaque_at_bottom { 1.0 - t } else { t };
            ctx.set_fill_color(Color::rgba(c.r, c.g, c.b, a * max_alpha));
            ctx.begin_path();
            ctx.rect(x, y + i as f64 * strip_h, w, strip_h + 0.5);
            ctx.fill();
        }
    }

    /// Draw a horizontal gradient rect using `STEPS` thin strips.
    ///
    /// When `opaque_at_left` is `true` the gradient runs opaque→transparent
    /// left-to-right (left edge fade); when `false` it runs
    /// transparent→opaque left-to-right (right edge fade).  Without width
    /// nothing is painted: the strips overlap by half a pixel, which alone
    /// would show.
    // Each argument is a distinct drawing/geometry input; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    fn fill_h_gradient(
        ctx: &mut dyn DrawCtx,
        c: Color,
        max_alpha: f32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        opaque_at_left: bool,
    ) {
        if w <= 0.0 {
            return;
        }
        const STEPS: usize = 64;
        let strip_w = w / STEPS as f64;
        for i in 0..STEPS {
            let t = (i as f32 + 0.5) / STEPS as f32;
            let a = if opaque_at_left { 1.0 - t } else { t };
            ctx.set_fill_color(Color::rgba(c.r, c.g, c.b, a * max_alpha));
            ctx.begin_path();
            ctx.rect(x + i as f64 * strip_w, y, strip_w + 0.5, h);
            ctx.fill();
        }
    }
}

/// Deliver `Widget::on_ancestor_scrolled` to `widget` and its whole subtree.
fn notify_ancestor_scrolled(widget: &mut dyn Widget) {
    widget.on_ancestor_scrolled();
    for child in widget.children_mut().iter_mut() {
        notify_ancestor_scrolled(child.as_mut());
    }
}

/// Whether any direct child of `content` lies outside a `size` box at the
/// origin — the sign that `content` placed its children against the
/// unbounded measuring size rather than the size it will be given.
fn children_outside(content: &dyn Widget, size: Size) -> bool {
    const SLACK: f64 = 0.5;
    content.children().iter().any(|c| {
        let b = c.bounds();
        b.y < -SLACK
            || b.y + b.height > size.height + SLACK
            || b.x < -SLACK
            || b.x + b.width > size.width + SLACK
    })
}
