//! `impl DrawCtx for WgpuGfxCtx` — the full drawing interface.
//!
//! State setters and path-building methods are fully implemented here; they
//! work from Phase 1 onwards.  Rendering methods (`fill`, `stroke`, `fill_text`,
//! etc.) push [`DrawCommand`] entries into `self.commands` and are flushed by
//! [`WgpuGfxCtx::end_frame`] (implemented in Phase 4).
//!
//! `set_blend_mode` is honoured per draw by `comp_op.rs`.
//!
//! The screenshot-capture methods delegate to `screenshot_capture.rs`, which
//! owns the capture texture, its textured re-draw, and both readback paths.

use super::*;
use agg_gui::draw_ctx::{DrawCtx, PaintNesting};
use agg_gui::text::{measure_text_metrics_with, TextMetrics, TextShapeHints};
use agg_gui::CompOp;
use agg_rust::basics::PATH_FLAGS_NONE;

impl DrawCtx for WgpuGfxCtx {
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self as &mut dyn std::any::Any)
    }

    // ── State ─────────────────────────────────────────────────────────────────

    fn set_fill_color(&mut self, c: Color) {
        self.fill_color = c;
        self.fill_linear_gradient = None;
        self.fill_radial_gradient = None;
    }

    fn set_fill_linear_gradient(&mut self, gradient: LinearGradientPaint) {
        self.fill_linear_gradient = Some(gradient);
        self.fill_radial_gradient = None;
    }

    fn supports_fill_linear_gradient(&self) -> bool {
        true
    }

    fn set_fill_radial_gradient(&mut self, gradient: RadialGradientPaint) {
        self.fill_linear_gradient = None;
        self.fill_radial_gradient = Some(gradient);
    }

    fn supports_fill_radial_gradient(&self) -> bool {
        true
    }

    fn set_stroke_color(&mut self, c: Color) {
        self.stroke_color = c;
        self.stroke_linear_gradient = None;
        self.stroke_radial_gradient = None;
    }

    fn set_stroke_linear_gradient(&mut self, gradient: LinearGradientPaint) {
        self.stroke_linear_gradient = Some(gradient);
        self.stroke_radial_gradient = None;
    }

    fn supports_stroke_linear_gradient(&self) -> bool {
        true
    }

    fn set_stroke_radial_gradient(&mut self, gradient: RadialGradientPaint) {
        self.stroke_linear_gradient = None;
        self.stroke_radial_gradient = Some(gradient);
    }

    fn supports_stroke_radial_gradient(&self) -> bool {
        true
    }

    fn set_line_width(&mut self, w: f64) {
        self.line_width = w;
    }

    fn set_line_join(&mut self, j: LineJoin) {
        self.line_join = j;
    }

    fn set_line_cap(&mut self, c: LineCap) {
        self.line_cap = c;
    }

    fn set_miter_limit(&mut self, limit: f64) {
        self.miter_limit = limit.max(1.0);
    }

    fn set_line_dash(&mut self, dashes: &[f64], offset: f64) {
        self.line_dash.clear();
        self.line_dash
            .extend(dashes.iter().copied().filter(|v| *v > 0.0));
        self.dash_offset = offset;
    }

    fn set_blend_mode(&mut self, mode: CompOp) {
        // Applied per draw by `draw_with_blend_mode` (comp_op.rs).
        self.blend_mode = mode;
    }

    fn set_global_alpha(&mut self, a: f64) {
        self.global_alpha = a;
    }

    fn set_fill_rule(&mut self, rule: agg_gui::draw_ctx::FillRule) {
        self.fill_rule = rule;
    }

    // ── Font ──────────────────────────────────────────────────────────────────

    fn set_font(&mut self, font: std::sync::Arc<Font>) {
        self.font = Some(font);
    }

    fn set_font_size(&mut self, size: f64) {
        self.font_size = size;
    }

    // ── Clipping ──────────────────────────────────────────────────────────────

    fn clip_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        // Transform clip corners through the CTM to screen space.
        let (mut x0, mut y0) = (x, y);
        let (mut x1, mut y1) = (x + w, y + h);
        self.ctm().transform(&mut x0, &mut y0);
        self.ctm().transform(&mut x1, &mut y1);
        let (lx, rx) = if x0 < x1 { (x0, x1) } else { (x1, x0) };
        let (by, ty) = if y0 < y1 { (y0, y1) } else { (y1, y0) };
        let [nx, ny, nw, nh] = Self::compute_scissor(lx, by, rx, ty);

        // Intersect with the existing scissor so parent clips constrain children.
        let [ix, iy, iw, ih] = if let Some([ex, ey, ew, eh]) = self.current_clip() {
            let nx2 = nx.saturating_add(nw).min(ex.saturating_add(ew));
            let ny2 = ny.saturating_add(nh).min(ey.saturating_add(eh));
            let rx2 = nx.max(ex);
            let ry2 = ny.max(ey);
            [
                rx2,
                ry2,
                nx2.saturating_sub(rx2).max(0),
                ny2.saturating_sub(ry2).max(0),
            ]
        } else {
            [nx, ny, nw, nh]
        };

        self.state_stack.last_mut().unwrap().1 = Some([ix, iy, iw, ih]);
    }

    fn reset_clip(&mut self) {
        self.state_stack.last_mut().unwrap().1 = None;
    }

    fn clip_path(&mut self) {
        self.clip_path_impl();
    }

    fn supports_clip_path(&self) -> bool {
        true
    }

    // ── Clear ─────────────────────────────────────────────────────────────────

    fn clear(&mut self, color: Color) {
        // Before anything is drawn this replaces the frame's own clear, so a
        // paint that starts by clearing gets its colour.
        self.queue_leading_clear(color);
    }

    // ── Path building ─────────────────────────────────────────────────────────

    fn begin_path(&mut self) {
        self.path = PathStorage::new();
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f64, y: f64) {
        self.path.line_to(x, y);
    }

    fn cubic_to(&mut self, cx1: f64, cy1: f64, cx2: f64, cy2: f64, x: f64, y: f64) {
        self.path.curve4(cx1, cy1, cx2, cy2, x, y);
    }

    fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        self.path.curve3(cx, cy, x, y);
    }

    fn arc_to(&mut self, cx: f64, cy: f64, r: f64, start_angle: f64, end_angle: f64, ccw: bool) {
        let transform = *self.ctm();
        agg_gui::draw_ctx::defaults::append_arc_for(
            &mut self.path,
            &transform,
            cx,
            cy,
            r,
            start_angle,
            end_angle,
            ccw,
        );
    }

    fn circle(&mut self, cx: f64, cy: f64, r: f64) {
        let transform = *self.ctm();
        agg_gui::draw_ctx::defaults::append_circle_for(&mut self.path, &transform, cx, cy, r);
    }

    fn fill_disjoint_circles(&mut self, centers: &[(f64, f64)], radius: f64) {
        if self.fill_linear_gradient.is_some() || self.fill_radial_gradient.is_some() {
            agg_gui::draw_ctx::defaults::fill_disjoint_circles(self, centers, radius);
        } else {
            self.begin_path();
            if !centers.is_empty() && radius.is_finite() && radius > 0. {
                self.fill_circle_batch(centers, radius);
            }
        }
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.path.move_to(x, y);
        self.path.line_to(x + w, y);
        self.path.line_to(x + w, y + h);
        self.path.line_to(x, y + h);
        self.path.close_polygon(PATH_FLAGS_NONE);
    }

    fn rounded_rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let transform = *self.ctm();
        agg_gui::draw_ctx::defaults::append_rounded_rect_for(
            &mut self.path,
            &transform,
            x,
            y,
            w,
            h,
            r,
        );
    }

    fn close_path(&mut self) {
        self.path.close_polygon(PATH_FLAGS_NONE);
    }

    // ── Path drawing ──────────────────────────────────────────────────────────

    fn fill(&mut self) {
        self.do_fill();
    }

    fn stroke(&mut self) {
        self.do_stroke();
    }

    fn fill_and_stroke(&mut self) {
        // Re-use the path for both operations; path is not consumed by tessellation.
        self.do_fill();
        self.do_stroke();
    }

    fn draw_triangles_aa(&mut self, vertices: &[[f32; 3]], indices: &[u32], color: Color) {
        if vertices.is_empty() || indices.is_empty() {
            return;
        }
        // Apply the current CTM to each vertex's XY; alpha passes through.
        let ctm = *self.ctm();
        let transformed: Vec<[f32; 3]> = vertices
            .iter()
            .map(|v| {
                let (mut x, mut y) = (v[0] as f64, v[1] as f64);
                ctm.transform(&mut x, &mut y);
                [x as f32, y as f32, v[2]]
            })
            .collect();
        self.commands.push(DrawCommand::AaSolid {
            verts: transformed,
            indices: indices.to_vec(),
            color,
            global_alpha: self.global_alpha as f32,
            clip: self.current_clip(),
        });
    }

    // ── Text ──────────────────────────────────────────────────────────────────

    fn fill_text(&mut self, text: &str, x: f64, y: f64) {
        self.fill_text_impl(text, x, y, &TextShapeHints::default());
    }

    fn fill_text_with(&mut self, text: &str, x: f64, y: f64, hints: &TextShapeHints) {
        self.fill_text_impl(text, x, y, hints);
    }

    fn fill_text_gsv(&mut self, _text: &str, _x: f64, _y: f64, _size: f64) {
        // GSV (Glyph-Stroke-Vector) font is AGG-specific; not available in the
        // wgpu path.  Silently ignore — used only in placeholder widgets.
    }

    fn measure_text(&self, text: &str) -> Option<TextMetrics> {
        let font = self.font.as_ref()?;
        Some(measure_text_metrics_with(
            font,
            text,
            self.font_size,
            &TextShapeHints::default(),
        ))
    }

    fn measure_text_with(&self, text: &str, hints: &TextShapeHints) -> Option<TextMetrics> {
        let font = self.font.as_ref()?;
        Some(measure_text_metrics_with(font, text, self.font_size, hints))
    }

    // ── Image blitting ────────────────────────────────────────────────────────

    fn has_image_blit(&self) -> bool {
        true
    }

    fn draw_image_rgba(
        &mut self,
        data: &[u8],
        img_w: u32,
        img_h: u32,
        dst_x: f64,
        dst_y: f64,
        dst_w: f64,
        dst_h: f64,
    ) {
        self.draw_image_rgba_slice_impl(data, img_w, img_h, dst_x, dst_y, dst_w, dst_h);
    }

    fn draw_image_rgba_arc(
        &mut self,
        data: &std::sync::Arc<Vec<u8>>,
        img_w: u32,
        img_h: u32,
        dst_x: f64,
        dst_y: f64,
        dst_w: f64,
        dst_h: f64,
    ) {
        self.draw_image_rgba_arc_impl(data, img_w, img_h, dst_x, dst_y, dst_w, dst_h);
    }

    fn draw_image_rgba_arc_sampled(
        &mut self,
        data: &std::sync::Arc<Vec<u8>>,
        img_w: u32,
        img_h: u32,
        dst_x: f64,
        dst_y: f64,
        dst_w: f64,
        dst_h: f64,
        sampling: agg_gui::draw_ctx::ImageSampling,
    ) {
        self.draw_image_rgba_arc_sampled_impl(
            data, img_w, img_h, dst_x, dst_y, dst_w, dst_h, sampling,
        );
    }

    fn draw_image_rgba_corners(
        &mut self,
        data: &std::sync::Arc<Vec<u8>>,
        img_w: u32,
        img_h: u32,
        corners: [(f64, f64); 4],
    ) {
        self.draw_image_rgba_corners_impl(data, img_w, img_h, corners);
    }

    fn has_lcd_mask_composite(&self) -> bool {
        true
    }

    fn takes_lcd_image_over(&mut self, _left: i32, _bottom: i32, _right: i32, _top: i32) -> bool {
        // The same gate LCD text takes here: LCD on for this frame, and the
        // surface drawn into is opaque (the top level, or a layer whose caller
        // declared an opaque backdrop).  Pixels cannot be read back, so the
        // footprint is not scanned.
        self.lcd_mode && self.text_dst_is_opaque()
    }

    fn draw_lcd_mask(
        &mut self,
        mask: &[u8],
        mask_w: u32,
        mask_h: u32,
        src_color: agg_gui::Color,
        dst_x: f64,
        dst_y: f64,
    ) {
        self.draw_lcd_mask_slice_impl(mask, mask_w, mask_h, src_color, dst_x, dst_y);
    }

    fn draw_lcd_mask_arc(
        &mut self,
        mask: &std::sync::Arc<Vec<u8>>,
        mask_w: u32,
        mask_h: u32,
        src_color: agg_gui::Color,
        dst_x: f64,
        dst_y: f64,
    ) {
        self.draw_lcd_mask_arc_impl(mask, mask_w, mask_h, src_color, dst_x, dst_y);
    }

    fn draw_lcd_backbuffer_arc(
        &mut self,
        color: &std::sync::Arc<Vec<u8>>,
        alpha: &std::sync::Arc<Vec<u8>>,
        content_version: u64,
        w: u32,
        h: u32,
        dst_x: f64,
        dst_y: f64,
        dst_w: f64,
        dst_h: f64,
    ) {
        self.draw_lcd_backbuffer_arc_impl(
            color,
            alpha,
            content_version,
            w,
            h,
            dst_x,
            dst_y,
            dst_w,
            dst_h,
        );
    }

    // ── Transform ─────────────────────────────────────────────────────────────

    fn transform(&self) -> TransAffine {
        *self.ctm()
    }

    fn root_transform(&self) -> TransAffine {
        // Each layer origin is in its parent's device pixels, so it is added
        // AFTER the in-layer CTM (post-multiply), innermost layer first.
        let mut t = *self.ctm();
        for layer in self.layer_stack.iter().rev() {
            t.multiply(&TransAffine::new_translation(
                layer.origin_x,
                layer.origin_y,
            ));
        }
        t
    }

    fn save(&mut self) {
        let top = *self.state_stack.last().unwrap();
        self.state_stack.push(top);
        let paint = self.paint_state();
        self.paint_state_stack.push(paint);
    }

    fn restore(&mut self) {
        // A clip layer owns the state that was live when `clip_path()` ran, so
        // a single-entry local stack means this restore ends the clip's scope:
        // composite the clip layer(s) first, then do the normal restore.
        while self.state_stack.len() == 1
            && self
                .layer_stack
                .last()
                .is_some_and(|l| l.clip_mask.is_some())
        {
            self.pop_layer_impl();
        }
        if self.state_stack.len() > 1 {
            self.state_stack.pop();
            if let Some(paint) = self.paint_state_stack.pop() {
                self.set_paint_state(paint);
            }
            // Scissor is deferred; no GPU state to restore immediately.
            self.apply_scissor();
        }
    }

    fn translate(&mut self, tx: f64, ty: f64) {
        self.ctm_mut()
            .premultiply(&TransAffine::new_translation(tx, ty));
    }

    fn rotate(&mut self, radians: f64) {
        self.ctm_mut()
            .premultiply(&TransAffine::new_rotation(radians));
    }

    fn scale(&mut self, sx: f64, sy: f64) {
        self.ctm_mut()
            .premultiply(&TransAffine::new_scaling(sx, sy));
    }

    fn set_transform(&mut self, m: TransAffine) {
        *self.ctm_mut() = m;
    }

    fn reset_transform(&mut self) {
        *self.ctm_mut() = TransAffine::new();
    }

    // ── Compositing layers ────────────────────────────────────────────────────

    fn supports_compositing_layers(&self) -> bool {
        true
    }

    fn supports_retained_layers(&self) -> bool {
        true
    }

    fn push_layer(&mut self, width: f64, height: f64) {
        self.push_layer_with_alpha_impl(width, height, 1.0, None);
    }

    fn push_layer_with_alpha(&mut self, width: f64, height: f64, alpha: f64) {
        self.push_layer_with_alpha_impl(width, height, alpha, None);
    }

    fn pop_layer(&mut self) {
        self.pop_layer_impl();
    }

    fn paint_nesting(&self) -> PaintNesting {
        PaintNesting {
            layers: self.layer_stack.len(),
            // `state_stack` always holds the base entry.
            saves: self.state_stack.len().saturating_sub(1),
        }
    }

    fn unwind_paint_nesting(&mut self, to: PaintNesting) {
        while self.layer_stack.len() > to.layers {
            self.pop_layer_impl();
        }
        while self.state_stack.len().saturating_sub(1) > to.saves {
            self.restore();
        }
    }

    fn set_layer_rounded_clip(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        self.set_layer_rounded_clip_impl(x, y, w, h, r);
    }

    fn set_layer_opaque_backdrop(&mut self, opaque: bool) {
        self.set_layer_opaque_backdrop_impl(opaque);
    }

    fn composite_retained_layer(&mut self, key: u64, width: f64, height: f64, alpha: f64) -> bool {
        self.composite_retained_layer_impl(key, width, height, alpha)
    }

    fn composite_retained_layer_scaled(
        &mut self,
        key: u64,
        width: f64,
        height: f64,
        alpha: f64,
    ) -> bool {
        self.composite_retained_layer_scaled_impl(key, width, height, alpha)
    }

    fn push_retained_layer_with_alpha(&mut self, key: u64, width: f64, height: f64, alpha: f64) {
        self.push_layer_with_alpha_impl(width, height, alpha, Some(key));
    }

    // ── GL / GPU content ──────────────────────────────────────────────────────

    fn gl_paint(&mut self, _screen_rect: agg_gui::Rect, _painter: &mut dyn agg_gui::GlPaint) {
        // TEMPORARY: gl_paint is a no-op on the wgpu backend.
        //
        // The previous synchronous-flush approach caused two architectural
        // problems when the painter ran inside a layer (e.g. the cube widget
        // inside a "3D Animation" window):
        //   1. `target_view` was hard-wired to the surface, so bar-grid draws
        //      went to the surface and were then *covered* by the layer
        //      composite quad on pop_layer.
        //   2. The mid-frame `flush_to_surface` discarded the local target /
        //      load-op state, so 2-D draws after the painter targeted the
        //      surface instead of the active layer — and on tile-based GPUs
        //      this manifested as a hang under continuous repaint.
        //
        // The clean fix is the deferred `DrawCommand::Custom` command, queued
        // via an `as_any_mut` downcast on `DrawCtx` plus
        // `WgpuGfxCtx::push_custom_render`, with the layer target plumbed
        // through the deferred-flush state machine — see `custom_render`.
        // GPU widgets should use that hook; `gl_paint` stays a no-op here.
    }

    // ── Screenshot capture (GPU-direct path) ──────────────────────────────────

    fn capture_screenshot(&mut self) -> bool {
        self.capture_screenshot_impl()
    }

    fn has_captured_screenshot(&self) -> bool {
        self.capture_texture.is_some()
    }

    fn captured_screenshot_size(&self) -> Option<(u32, u32)> {
        self.capture_texture.as_ref().map(|(_, _, w, h)| (*w, *h))
    }

    fn draw_captured_screenshot(&mut self, dst_x: f64, dst_y: f64, dst_w: f64, dst_h: f64) -> bool {
        self.draw_captured_screenshot_impl(dst_x, dst_y, dst_w, dst_h)
    }

    fn read_captured_screenshot(&mut self) -> (Vec<u8>, u32, u32) {
        self.read_captured_screenshot_impl()
    }
}
