//! The `Widget` impl for [`TextArea`]: focus and input-method hooks, layout
//! and the cached paint, the overlay pass (frame in band mode, scroll bar,
//! caret), and the app-level overlays (context menu, touch selection
//! handles and toolbar, the suggestion list of `suggestions.rs`). Event
//! handling is `event_impl.rs`.

use super::*;

pub(crate) use super::geometry::caret_visible_segment;

/// The most bytes of text [`Widget::measure_min_height`] wraps whole to
/// count its rows exactly; a longer text is counted from the rows the area
/// keeps, or estimated where counting would shape (see that method).
pub(super) const EXACT_MEASURE_LIMIT: usize = 64 * 1024;

impl Widget for TextArea {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "TextArea"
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

    fn is_focusable(&self) -> bool {
        self.enabled_now()
    }

    fn is_enabled(&self) -> bool {
        self.enabled_now()
    }

    fn try_set_enabled(&mut self, enabled: bool) -> bool {
        // The inspector pins the state: a bound cell no longer overrides it.
        self.enabled_cell = None;
        self.set_enabled(enabled);
        true
    }

    fn focus_id(&self) -> Option<crate::focus::FocusId> {
        self.focus_request_id
    }

    fn accepts_text_input(&self) -> bool {
        // A read-only area keeps focus but asks for no on-screen keyboard.
        self.enabled_now() && !self.read_only
    }

    fn ime_cursor_area(&self) -> Option<Rect> {
        let st = self.edit.borrow();
        let cursor = st.cursor;
        drop(st);
        let p = self.pos_for_cursor(cursor);
        Some(Rect::new(p.x, p.y, 1.0, self.cached_line_h.max(1.0)))
    }

    fn text_input_value(&self) -> Option<String> {
        Some(self.committed_text())
    }

    /// The shared buffer at its epoch, while no composition is shown in it
    /// (the committed text is then the buffer's whole text).
    fn text_input_revision(&self) -> Option<crate::widget::TextRevision> {
        self.composition
            .is_none()
            .then(|| crate::widget::TextRevision::new(Rc::clone(&self.edit)))
    }

    fn text_before_caret(&self) -> Option<String> {
        self.text_up_to_caret()
    }

    fn text_selection(&self) -> Option<crate::widget::TextSelection> {
        let (anchor, caret) = self.anchor_and_caret();
        Some(crate::widget::TextSelection::new(anchor, caret))
    }

    fn set_text_selection(&mut self, selection: crate::widget::TextSelection) -> bool {
        self.set_anchor_and_caret(selection.anchor, selection.caret);
        true
    }

    fn is_multi_line_text(&self) -> bool {
        true
    }

    fn text_input_hints(&self) -> crate::widgets::on_screen_keyboard::TextInputHints {
        self.keyboard_hints()
    }

    fn caret_word(&self) -> Option<crate::widget::CaretWord> {
        self.caret_word_now()
    }

    fn replace_before_caret(&mut self, bytes: usize, text: &str) -> bool {
        self.replace_before_caret_now(bytes, text)
    }

    fn resume_text_input(&mut self, caret: usize, composition: &str, in_text: bool) -> bool {
        self.resume_composition(caret, composition, in_text)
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

    fn backbuffer_cache_mut(&mut self) -> Option<&mut BackbufferCache> {
        Some(&mut self.cache)
    }

    fn backbuffer_band(&self) -> Option<crate::widget::BackbufferBand> {
        self.backbuffer_band_impl()
    }

    fn backbuffer_band_clip_y(&self) -> Option<(f64, f64)> {
        self.band_blit_clip_y()
    }

    /// A closure highlighter may read anything outside the area, and a child
    /// pushed into it would paint into its cache, so with either the area
    /// follows async-state changes. Otherwise `false` while the cache
    /// signature is current: everything the cached bitmap shows is in it
    /// (`layout` compares it: text, selection, wrapping, scroll,
    /// alignment, focus, hover, size, and a stateful highlighter's
    /// `revision`) or follows the theme and typography epochs.
    fn depends_on_async_state(&self) -> bool {
        self.highlighter.is_some()
            || !self.children.is_empty()
            || self.last_sig.as_ref() != Some(&self.cache_sig())
    }

    fn backbuffer_mode(&self) -> BackbufferMode {
        // Same decision as `Label` / `TextField`: LCD-subpixel coverage buffer
        // when the global toggle is on (default at scale ≤ 1.25; an explicit choice at any scale), grayscale
        // RGBA otherwise. `backbuffer_mode`'s mode-flip detection in
        // `paint_subtree_backbuffered` re-rasters when the toggle changes.
        if crate::font_settings::lcd_enabled() {
            BackbufferMode::LcdCoverage
        } else {
            BackbufferMode::Rgba
        }
    }

    fn measure_min_height(&self, available_w: f64) -> f64 {
        // Wrap our text at the supplied width and report the total
        // visual height + vertical padding.  This is what an
        // ancestor `Window::tight_content_fit` sums to derive a
        // window minimum that prevents text from going off-screen,
        // even when this widget sits in a flex-fill slot whose
        // `layout` would otherwise just return the available area.
        //
        // The same wrap `layout` makes (`wrap.rs`), counted rather than
        // kept: it doesn't mutate any cache.  Always at least one line so
        // the cursor has somewhere to sit.  A text past
        // [`EXACT_MEASURE_LIMIT`] is not wrapped whole for this: the rows
        // the area already wrapped at this width for this text are counted
        // as they are (estimates included), and otherwise its lines are
        // counted as the lazy wrap takes them (`lazy_wrap.rs`), shaping
        // nothing.
        let inner_w = (available_w - self.padding * 2.0).max(1.0);
        let st = self.edit.borrow();
        let lines = if st.text.len() <= EXACT_MEASURE_LIMIT {
            wrap::count_rows(&self.font, &st.text, self.font_size, inner_w)
        } else if self.word_wrap
            && self.cached_epoch == st.epoch
            && (self.wrapped_width - inner_w).abs() < 0.5
            && self.row_count() > 0
        {
            self.row_count()
        } else {
            lazy_wrap::estimate_rows(&self.font, &st.text, self.font_size, inner_w)
        };
        drop(st);
        let line_h = self.line_advance();
        (lines.max(1) as f64) * line_h + self.padding * 2.0
    }

    fn scroll_rect_into_view(&mut self, rect: Rect) -> bool {
        self.scroll_local_rect_into_view(rect)
    }

    fn layout(&mut self, available: Size) -> Size {
        // An owner's cell can disable a focused area without a call into it.
        if !self.enabled_now() && self.focused {
            self.release_focus_state();
        }
        if !self.enabled_now() {
            self.touch_selection.hide();
        }
        // Fill the slot we're given.  A parent that allocates us via
        // a flex-weight gets everything; a parent that asks for our
        // natural size gets the same (the caller is opting into
        // "whatever you want" with `available`).
        let w = available.width.max(self.padding * 2.0 + 20.0);
        let h = available
            .height
            .max(self.padding * 2.0 + self.min_text_height());
        self.bounds = Rect::new(0.0, 0.0, w, h);
        let inner_w = self.inner_width().max(1.0);
        // `refresh_wrap` adds the edited row range to `pending_repaint` when
        // it re-wraps (an edit's own funnel may have done so already, before
        // this layout); it waits there for the paint (`band.rs`).
        self.refresh_wrap(inner_w);
        self.vbar.content = self.content_height();
        let resolved = self.inner_width().max(1.0);
        if resolved != inner_w {
            self.refresh_wrap(resolved);
        }
        self.sync_scroll();
        self.restore_scroll_if_pending(available);
        // Catch cursor moves made straight through the shared TextEditState
        // (e.g. the demo's "start"/"end" buttons) that bypass the edit funnel
        // and thus never ran ensure_cursor_visible. The first layout only
        // records the baseline so seeding a caret at the end doesn't force an
        // unexpected scroll before the user interacts.
        let cursor = self.edit.borrow().cursor;
        if matches!(self.last_layout_cursor, Some(prev) if prev != cursor) {
            self.ensure_cursor_visible();
        }
        self.last_layout_cursor = Some(cursor);

        // A touch handle held past the top or bottom edge keeps scrolling
        // (before the band is planned, so it plans for the new offset).
        crate::widgets::touch_selection::tick(self);

        // Wrap the lines in and around the view that are not wrapped yet,
        // keeping the line at the top of the view in place (`lazy_wrap.rs`),
        // before the band is planned over their rows.
        self.resolve_view();
        // And the lines around the caret's, wherever the view is (a text set
        // with the caret at its end, a new width): the caret paint, the
        // input-method area and `insert_bar_position` read the caret's row
        // after this layout without resolving it themselves.
        self.resolve_around_caret();

        // Re-plan the over-scan band now that wrap + offset are settled. This
        // only re-anchors (and thus changes the sig → re-raster) when the offset
        // has left the band; ordinary in-band scrolling is a no-op here.
        self.recompute_band();

        // Highlight (stateful highlighter only) through the last row the band
        // paints, and note the rows it recoloured for the strip plan below.
        self.refresh_highlight();

        // Decide whether the next re-raster can be confined to the edited line
        // strip. Must run before `last_sig` is overwritten below (it compares
        // this layout's state against the previous layout's signature).
        self.plan_dirty_strip();

        // The signature is the single source of truth for whether the cached
        // bitmap must re-raster: it captures every paint-affecting input (text,
        // selection, band anchor, focus/hover, size, alignment, font size).
        // The caret (its blink and, while collapsed, its position), the
        // scrollbar and the border paint in `paint_overlay`, so a caret move
        // rasters nothing; an in-band scroll only shifts the blit; and
        // theme / typography / async invalidation is tracked by separate epochs
        // in `paint_subtree_backbuffered`.
        //
        // On a sig CHANGE we invalidate. On NO change we also *clear* any dirty
        // flag the event dispatcher set: a consumed wheel/scrollbar scroll bumps
        // the invalidation epoch (so retained ancestors like a Window FBO
        // recomposite the moved blit), which `dispatch_event` turns into a
        // `mark_dirty` on this widget — but for an in-band scroll that must be a
        // pure re-blit, NOT an expensive LCD re-raster. Making the sig
        // authoritative here is what lets the over-scan band actually pay off.
        let sig = self.cache_sig();
        if self.last_sig.as_ref() != Some(&sig) {
            self.last_sig = Some(sig);
            self.sig_unrastered = true;
            self.cache.invalidate();
        } else if !self.sig_unrastered {
            // Only a dirty mark with no signature change behind it is cleared: a second layout
            // before the paint finds the same signature as the first, whose change the bitmap
            // still has to show.
            self.cache.dirty = false;
        }
        Size::new(w, h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        // TEMPORARY env-gated (AGG_PAINT_TIMING) per-section timing; see the emit
        // at the end of this fn (strip frames only). Cheap when off.
        use crate::widget::paint_timing as pt;
        let mut tt = pt::TextAreaPaintTiming::default();
        let mut t = pt::start();

        let v = ctx.visuals();
        let w = self.inner_width() + self.padding * 2.;

        // The framework only calls `paint` when the backbuffer is dirty, so this
        // counts real re-rasters. The band tests assert in-band scrolling never
        // reaches here.
        self.raster_count.set(self.raster_count.get() + 1);
        self.sig_unrastered = false;
        // This raster brings the buffer up to the current state, strip or not.
        self.pending_repaint = band::PendingRepaint::Clean;

        // Band mode: raster at the band's fixed anchor (not the live offset) so
        // the bitmap is scroll-stable, and paint over-scan content above/below.
        let band = self.band.active;
        if band {
            self.render_band_offset.set(Some(self.band.anchor));
        }
        // Dirty-line-strip re-raster: an in-place edit repaints ONLY the changed
        // line strip into the retained band buffer (see `band.rs`). It engages
        // only when the framework granted the strip (`partial_allowed`), which
        // it does only for the strip `backbuffer_band` reported from the same
        // `planned_strip`; otherwise this is a full band repaint into a
        // cleared buffer.
        let strip = if band && self.cache.partial_allowed && self.cache.partial_strip_y.is_some() {
            self.planned_strip()
        } else {
            None
        };
        if strip.is_some() {
            self.strip_raster_count
                .set(self.strip_raster_count.get() + 1);
        }

        // Vertical extent painted into the buffer: the padded inner rect,
        // expanded by the over-scan margins in band mode, then narrowed to the
        // edited line strip when doing a partial re-raster.
        // The strip's extent is the framework's: the planned rows widened to
        // whole device rows, the ones it cleared and will copy
        // (`BackbufferCache::partial_strip_y`).
        let strip_rows = strip.and(self.cache.partial_strip_y);
        let (clip_lo, clip_hi) = strip_rows.unwrap_or_else(|| self.band_clip_y());
        // A strip draws every line a full repaint draws whose ink can reach
        // its rows: the lines inside the band (the full repaint's cull), less
        // those whose ink (`ink_reach`, the bound `dirty_strip_y` sizes the
        // strip by) cannot reach them. A line's ink can reach rows outside its
        // own cell at a tight line spacing, so the strip is no cell cull.
        let (band_lo, band_hi) = self.band_clip_y();
        let reach = if strip_rows.is_some() {
            self.ink_reach()
        } else {
            (0.0, 0.0)
        };

        // Background — theme widget fill, shaped for band / strip / plain
        // rasters (none when frameless); see `frame.rs`.
        tt.head_ms = pt::ms(&t);
        t = pt::start();
        self.paint_background(ctx, &v, strip.map(|_| (clip_lo, clip_hi)));
        tt.bg_fill_ms = pt::ms(&t);

        // Clip content to the padded inner width and the (band-expanded, or
        // strip-narrowed) inner height so overflow text can't leak sideways
        // across the border. Text that bleeds into the top/bottom padding while
        // scrolling is covered by the padding-ring fill in `paint_overlay`
        // (framed) or clipped out of the band blit by the framework
        // (frameless, `band_blit_clip_y`).
        t = pt::start();
        ctx.clip_rect(
            self.padding,
            clip_lo,
            (w - self.padding * 2.0).max(0.0),
            (clip_hi - clip_lo).max(0.0),
        );

        ctx.set_font(Arc::clone(&self.font));
        ctx.set_font_size(self.font_size);
        tt.clip_ms = pt::ms(&t);

        // ── Selection highlight ───────────────────────────────────
        t = pt::start();
        // Only the caret, the anchor and whether the text is empty are read
        // here: copying the state would copy the whole text every raster.
        let (cursor, anchor, text_empty) = {
            let st = self.edit.borrow();
            (st.cursor, st.anchor, st.text.is_empty())
        };
        tt.state_clone_ms = pt::ms(&t);
        t = pt::start(); // sel_loop
        if cursor != anchor {
            let lo = cursor.min(anchor);
            let hi = cursor.max(anchor);
            let hl_color = if self.focused {
                self.theme.selection_bg.unwrap_or(v.selection_bg)
            } else {
                self.theme
                    .selection_bg_unfocused
                    .unwrap_or(v.selection_bg_unfocused)
            };
            ctx.set_fill_color(hl_color);
            let near = self.rows_near_clip(clip_lo, clip_hi);
            let rows = self.rows();
            for line in rows.range(near) {
                let i = line.index;
                if line.end < lo || line.start > hi {
                    continue;
                }
                // Visible-range culling: skip lines wholly outside the (band-
                // expanded) clip band. Clipping already guarantees correctness;
                // this just avoids the per-line work for the thousands of lines
                // a large document keeps off-screen.
                let line_top = self.line_top_y(i);
                if line_top < clip_lo || line_top - self.cached_line_h > clip_hi {
                    continue;
                }
                let sel_s = lo.max(line.start) - line.start;
                let sel_e = hi.min(line.end) - line.start;
                let sel_e = sel_e.min(line.text.len());
                if sel_e <= sel_s {
                    continue;
                }
                let line_x = self.line_x_start(&line);
                // At the row's pens of those boundaries (`row_x.rs`, where a
                // left-to-right row paints them), through its checkpoints
                // when it is long (`long_row.rs`): an unwrapped line can be
                // megabytes.
                let (Some(to_s), Some(to_e)) = (line.text.get(..sel_s), line.text.get(..sel_e))
                else {
                    continue;
                };
                let x0 = line_x + self.row_caret_x(&line, to_s);
                let x1 = line_x + self.row_caret_x(&line, to_e);
                let line_bottom = line_top - self.cached_line_h;
                ctx.begin_path();
                ctx.rect(x0, line_bottom, x1 - x0, self.cached_line_h);
                ctx.fill();
            }
        }

        // ── Text ───────────────────────────────────────────────────
        tt.sel_loop_ms = pt::ms(&t);
        t = pt::start();
        let text_color = self.text_color(&v);
        // Muted text is the hint's colour, the theme's "not real text yet".
        let muted_color = self.theme.placeholder_color_for(self.focused, v.text_dim);
        ctx.set_fill_color(text_color);
        // The rows visited reach as far past the clip as a line's ink can
        // (`reach`, zero outside a strip), so a line whose ink falls into a
        // strip from many rows away at a tight spacing is still drawn.
        let near = self.rows_near_clip(clip_lo - reach.0, clip_hi + reach.1);
        let rows = self.rows();
        for line in rows.range(near) {
            let i = line.index;
            if line.text.is_empty() {
                continue;
            }
            // Visible-range culling (see the selection loop): skip lines wholly
            // outside the band, and in a strip those whose ink cannot reach it.
            let line_top = self.line_top_y(i);
            if line_top < band_lo
                || line_top - self.cached_line_h > band_hi
                || !band::line_near_strip(self.line_baseline_y(i), strip_rows, reach)
            {
                continue;
            }
            tt.painted_lines += 1;
            let baseline_y = self.line_baseline_y(i);
            let x0 = self.line_x_start(&line);
            // A long row draws only the clusters in view (`long_row.rs`).
            if long_row::is_long(&line) {
                self.paint_long_row(
                    ctx,
                    &line,
                    x0,
                    baseline_y,
                    text_color,
                    muted_color,
                    (self.padding, w - self.padding),
                );
                continue;
            }
            match self.line_spans(&line, muted_color) {
                // Highlighted or muted path (`muted.rs`): paint each coloured
                // run at its measured x offset; gaps stay in the ambient
                // text colour. Runs outside the clip's sideways extent are
                // not drawn (an unwrapped line can be megabytes long).
                Some(spans) => {
                    let th = pt::start();
                    self.paint_highlighted_line(
                        ctx,
                        line.text,
                        &spans,
                        x0,
                        baseline_y,
                        text_color,
                        (self.padding, w - self.padding),
                    );
                    tt.hl_ms += pt::ms(&th);
                }
                None => {
                    ctx.fill_text(line.text, x0, baseline_y);
                }
            }
        }
        drop(rows);
        tt.text_loop_ms = pt::ms(&t);

        // ── Hint / placeholder when empty ──────────────────────────
        // Shown whenever the buffer is empty (egui shows hint text until the
        // first character is typed, regardless of focus), and honours the
        // same content alignment as real text.
        t = pt::start();
        if text_empty && !self.hint.is_empty() {
            let hint = self.theme.placeholder_color_for(self.focused, v.text_dim);
            ctx.set_fill_color(if self.enabled_now() {
                hint
            } else {
                Self::disabled_hint_color(hint)
            });
            let hint_w = measure_advance(&self.font, &self.hint, self.font_size);
            let slack = (self.inner_width() - hint_w).max(0.0);
            let hint_x = self.padding
                + match self.resolved_h_align() {
                    TextHAlign::Left => 0.0,
                    TextHAlign::Center => slack * 0.5,
                    TextHAlign::Right => slack,
                };
            let baseline_y = self.line_baseline_y(0);
            ctx.fill_text(&self.hint, hint_x, baseline_y);
        }

        ctx.reset_clip();

        // Border: baked into the cache for the plain (non-scrolling) path so it
        // stays byte-identical. In band mode the border would scroll with the
        // blitted content, so it (plus the padding-ring bg that hides text bled
        // into the padding while scrolling) is drawn fixed in `paint_overlay`.
        if !band {
            self.paint_border(ctx, &v);
        }

        // Clear the band anchor override so hit-test / caret / scroll math
        // outside `paint` see the live offset again, and drop the strip request
        // so a later full re-raster is never mistaken for a strip repaint.
        self.render_band_offset.set(None);
        self.render_dirty_lines.set(None);
        // The size this raster painted at, which a later strip must match.
        self.raster_size = Some(sig::size_bits(self.bounds));

        tt.tail_ms = pt::ms(&t);
        if strip.is_some() && pt::enabled() {
            tt.emit();
        }
    }

    fn paint_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        // Where the touch handles go, and whether a scrolled ancestor hides
        // the area (this pass runs inside the tree's clips).
        self.touch_selection.note_paint(ctx);
        // Band mode: the border + padding-ring bg live here (fixed) instead of
        // in the scrolling cache (framed only: a frameless band's padding rows
        // are clipped out of its blit). Drawn first so the scrollbar + caret
        // land on top, matching the plain path's z-order.
        if self.band.active {
            let v = ctx.visuals();
            self.paint_band_frame(ctx, &v);
        }

        // Vertical scroll bar (floating overlay). Painted here — after the
        // cache blit — so its hover/fade animation stays live without forcing
        // the text bitmap to re-raster each animation frame.
        self.paint_scrollbar(ctx);

        // Cursor blink (drawn in overlay so the blink doesn't
        // invalidate a cached text bitmap).  500 ms half-cycle.
        if !self.focused {
            return;
        }
        self.paint_preedit_underline(ctx);
        if let Some(t) = self.focus_time {
            let phase = (crate::clock::since(t).as_millis() / 500) as u64;
            self.blink_last_phase.set(phase);
            if phase % 2 == 1 {
                return;
            }
        }
        let cursor = self.edit.borrow().cursor;
        let p = self.pos_for_cursor(cursor);
        // `paint_overlay` is drawn AFTER the cached content blit and is NOT
        // clipped by the framework, so a caret whose line has been scrolled
        // (wheel/drag) outside the padded inner rect would otherwise streak
        // over the border/padding. Clamp its vertical span to the inner band
        // and skip entirely when the line is fully off-screen.
        let inner_lo = self.padding;
        let inner_hi = (self.bounds.height - self.padding).max(inner_lo);
        let Some((y0, y1)) = caret_visible_segment(p.y, self.cached_line_h, inner_lo, inner_hi)
        else {
            return;
        };
        let v = ctx.visuals();
        ctx.set_stroke_color(self.theme.cursor_color.unwrap_or(v.text_color));
        ctx.set_line_width(1.5);
        ctx.begin_path();
        ctx.move_to(p.x, y0);
        ctx.line_to(p.x, y1);
        ctx.stroke();
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        self.handle_event(event)
    }

    fn hit_test(&self, local_pos: Point) -> bool {
        local_pos.x >= 0.0
            && local_pos.x <= self.bounds.width
            && local_pos.y >= 0.0
            && local_pos.y <= self.bounds.height
    }

    fn properties(&self) -> Vec<(&'static str, String)> {
        let st = self.edit.borrow();
        vec![
            ("len", st.text.len().to_string()),
            ("cursor", st.cursor.to_string()),
            ("lines", self.row_count().to_string()),
            ("focused", self.focused.to_string()),
        ]
    }

    fn needs_draw(&self) -> bool {
        // Scrollbar fade/expand tween is a genuine per-frame animation while it
        // runs, so it keeps requesting frames.  The cursor blink, by contrast,
        // is transition-scheduled: report dirty only when wall-clock time has
        // crossed a 500 ms flip boundary since the last painted phase.  An idle
        // focused editor therefore wakes twice a second (see
        // `next_draw_deadline`) instead of every frame.
        if self.scrollbar_animating() {
            return true;
        }
        if self.touch_selection.needs_draw() {
            return true;
        }
        if !self.focused {
            return false;
        }
        let Some(t) = self.focus_time else {
            return false;
        };
        let current_phase = (crate::clock::since(t).as_millis() / 500) as u64;
        current_phase != self.blink_last_phase.get()
    }

    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        if !self.focused {
            return None;
        }
        let t = self.focus_time?;
        let ms = crate::clock::since(t).as_millis() as u64;
        let next_phase = (ms / 500) + 1;
        let blink = t + std::time::Duration::from_millis(next_phase * 500);
        // Android's caret handle fades on its own schedule.
        Some(match self.touch_selection.deadline() {
            Some(fade) => blink.min(fade),
            None => blink,
        })
    }

    /// While the right-click menu is open it must capture every event (clicks
    /// outside dismiss it, Escape closes it).
    fn has_active_modal(&self) -> bool {
        self.context_menu.is_open()
    }

    /// The open right-click menu; nothing of the text (`text_context_menu.rs`).
    fn access_node(&self) -> Option<crate::AccessNode> {
        self.context_menu.access_node()
    }

    fn perform_access_action(&mut self, action: &crate::AccessAction, part: Option<u64>) -> bool {
        let (done, chosen) = self.context_menu.perform_access_action(action, part);
        if let Some(chosen) = chosen {
            self.apply_text_menu_action(chosen);
        }
        done
    }

    /// The open right-click menu's rows ("Cut Menu Item", ...) and the open
    /// suggestion list ("Text Suggestions") with its rows in view ("[apple]
    /// Suggestion", `text_suggestion/names.rs`) for GUI automation.
    fn find_named_targets(&self, name: &str, out: &mut Vec<crate::NamedTarget>) {
        self.context_menu.named_row_targets(name, out);
        if let Some(ctrl) = self.text_suggestions() {
            ctrl.named_targets(name, out);
        }
    }

    /// The suggestion list, the context menu and the touch selection's
    /// handles and toolbar paint at app level so they can overflow the
    /// editor bounds.
    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        self.suggest_paint(ctx);
        crate::widgets::touch_selection::paint(self, ctx);
        let font =
            crate::font_settings::current_system_font().unwrap_or_else(|| Arc::clone(&self.font));
        self.context_menu.paint(ctx, font, self.font_size);
    }

    /// Presses on the suggestion list and on the touch handles and toolbar,
    /// which reach outside the editor, come to it.
    fn hit_test_global_overlay(&self, local_pos: Point) -> bool {
        self.text_suggestions()
            .is_some_and(|c| c.contains(local_pos))
            || crate::widgets::touch_selection::hit_test(self, local_pos)
    }

    /// The suggestion list is drawn unclipped over the window, so a scroll
    /// that may carry the area out of view closes it (`suggestions.rs`).
    fn on_ancestor_scrolled(&mut self) {
        self.suggest_close();
    }
}
