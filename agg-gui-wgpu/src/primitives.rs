//! Path tessellation methods on [`WgpuGfxCtx`].
//!
//! Mirrors `demo-gl/src/ctx_core/primitives.rs`: converts the accumulated AGG
//! path into AA-tessellated triangle meshes, then pushes the appropriate
//! `DrawCommand` variant (`AaSolid` or `Gradient`) onto `self.commands`.
//!
//! Solid fills and strokes honour the blend mode through
//! `draw_with_blend_mode` (`comp_op.rs`).
//!
//! `do_fill` and `do_stroke` are called by `fill()`, `stroke()`, and
//! `fill_and_stroke()` in `draw_ctx_impl.rs`.

use super::*;

use agg_gui::draw_ctx::defaults::{append_circle_for, curve_approximation_scale};
use agg_gui::draw_ctx::FillRule;
use agg_gui::gl_renderer::{tessellate_path_aa, tessellate_path_aa_texture, AA_HALO_WIDTH};
use agg_rust::conv_curve::ConvCurve;
use agg_rust::conv_dash::ConvDash;
use agg_rust::conv_stroke::ConvStroke;
use agg_rust::conv_transform::ConvTransform;

use crate::gradient::{
    build_linear_gradient_uniforms, build_radial_gradient_uniforms, gradient_ramp,
};

impl WgpuGfxCtx {
    /// Tessellate the current path as a fill and push the correct DrawCommand.
    ///
    /// **Solid fills** take the agg-sharp-port texture-AA path —
    /// `tessellate_path_aa_texture` emits a triangle-fan mesh whose
    /// texcoords drive the 1024-wide alpha-step texture, producing a
    /// sub-texel-wide AA transition right on the polygon edge (no
    /// outward halo bleeding into neighbours).
    ///
    /// **Gradient fills** still take the legacy per-vertex-α halo path
    /// for now — the gradient pipeline doesn't yet read the alpha-step
    /// texture; migrating it is a follow-up.
    pub(crate) fn do_fill(&mut self) {
        let transform = *self.ctm();
        let fill_rule = self.fill_rule;
        let has_gradient =
            self.fill_linear_gradient.is_some() || self.fill_radial_gradient.is_some();

        if has_gradient {
            let tess = {
                let mut curves = ConvCurve::new(&mut self.path);
                curves.set_approximation_scale(curve_approximation_scale(&transform));
                let mut transformed = ConvTransform::new(&mut curves, transform);
                tessellate_path_aa(&mut transformed, AA_HALO_WIDTH, fill_rule)
            };
            if let Some((verts, idx)) = tess {
                self.push_fill_tess(verts, idx, &transform);
            }
            return;
        }

        let tess = {
            let mut curves = ConvCurve::new(&mut self.path);
            curves.set_approximation_scale(curve_approximation_scale(&transform));
            let mut transformed = ConvTransform::new(&mut curves, transform);
            tessellate_path_aa_texture(&mut transformed, fill_rule)
        };
        if let Some((verts, indices)) = tess {
            self.push_aa_texture(verts, indices, self.fill_color);
        }
    }

    /// A translated triangle has the same boundary flags and AA coordinates.
    /// Tessellate the first circle in screen space as in the normal fill path.
    pub(crate) fn fill_circle_batch(&mut self, centers: &[(f64, f64)], radius: f64) {
        let transform = *self.ctm();
        let (cx, cy) = centers[0];
        let mut circle = PathStorage::new();
        append_circle_for(&mut circle, &transform, cx, cy, radius);
        let mut path = ConvTransform::new(&mut circle, transform);
        let Some((template, indices)) = tessellate_path_aa_texture(&mut path, self.fill_rule)
        else {
            return;
        };
        // Bound temporary geometry and keep indices within the command's u32 range.
        let batch_size = (65536 / template.len().max(1)).max(1);
        for batch in centers.chunks(batch_size) {
            let mut vertices = Vec::with_capacity(template.len() * batch.len());
            let mut triangles = Vec::with_capacity(indices.len() * batch.len());
            for &(mut x, mut y) in batch {
                x -= cx;
                y -= cy;
                transform.transform_2x2(&mut x, &mut y);
                let base = vertices.len() as u32;
                vertices.extend(template.iter().map(|v| agg_gui::gl_renderer::AaTexVertex {
                    pos: [
                        (x + f64::from(v.pos[0])) as f32,
                        (y + f64::from(v.pos[1])) as f32,
                    ],
                    uv: v.uv,
                }));
                triangles.extend(indices.iter().map(|i| base + i));
            }
            self.push_aa_texture(vertices, triangles, self.fill_color);
        }
    }

    /// Push a solid texture-AA shape under the current blend mode (gradients
    /// keep source-over, as in the software renderer — see `comp_op.rs`).
    fn push_aa_texture(
        &mut self,
        verts: Vec<agg_gui::gl_renderer::AaTexVertex>,
        indices: Vec<u32>,
        color: Color,
    ) {
        self.draw_with_blend_mode(color, |ctx, color| {
            ctx.commands.push(DrawCommand::AaTexture {
                verts,
                indices,
                color,
                global_alpha: ctx.global_alpha as f32,
                clip: ctx.current_clip(),
            });
        });
    }

    /// Tessellate the current path as a stroke and push the correct DrawCommand.
    ///
    /// Same split as `do_fill`: solid strokes go through the agg-sharp
    /// texture-AA path; gradient strokes keep the legacy halo path.
    pub(crate) fn do_stroke(&mut self) {
        let transform = *self.ctm();
        let width = self.line_width;
        let join = self.line_join;
        let cap = self.line_cap;
        let miter_limit = self.miter_limit;
        let dashes = self.line_dash.clone();
        let dash_offset = self.dash_offset;
        let has_gradient =
            self.stroke_linear_gradient.is_some() || self.stroke_radial_gradient.is_some();

        if has_gradient {
            let tess = {
                let mut curves = ConvCurve::new(&mut self.path);
                curves.set_approximation_scale(curve_approximation_scale(&transform));
                if dashes.is_empty() {
                    let mut stroke = ConvStroke::new(&mut curves);
                    stroke.set_width(width);
                    stroke.set_line_join(join);
                    stroke.set_line_cap(cap);
                    stroke.set_miter_limit(miter_limit);
                    let mut transformed = ConvTransform::new(&mut stroke, transform);
                    tessellate_path_aa(&mut transformed, AA_HALO_WIDTH, FillRule::NonZero)
                } else {
                    let mut dash = ConvDash::new(&mut curves);
                    configure_dashes(&mut dash, &dashes, dash_offset);
                    let mut stroke = ConvStroke::new(dash);
                    stroke.set_width(width);
                    stroke.set_line_join(join);
                    stroke.set_line_cap(cap);
                    stroke.set_miter_limit(miter_limit);
                    let mut transformed = ConvTransform::new(&mut stroke, transform);
                    tessellate_path_aa(&mut transformed, AA_HALO_WIDTH, FillRule::NonZero)
                }
            };
            if let Some((verts, idx)) = tess {
                self.push_stroke_tess(verts, idx, &transform);
            }
            return;
        }

        let tess = {
            let mut curves = ConvCurve::new(&mut self.path);
            curves.set_approximation_scale(curve_approximation_scale(&transform));
            if dashes.is_empty() {
                let mut stroke = ConvStroke::new(&mut curves);
                stroke.set_width(width);
                stroke.set_line_join(join);
                stroke.set_line_cap(cap);
                stroke.set_miter_limit(miter_limit);
                let mut transformed = ConvTransform::new(&mut stroke, transform);
                tessellate_path_aa_texture(&mut transformed, FillRule::NonZero)
            } else {
                let mut dash = ConvDash::new(&mut curves);
                configure_dashes(&mut dash, &dashes, dash_offset);
                let mut stroke = ConvStroke::new(dash);
                stroke.set_width(width);
                stroke.set_line_join(join);
                stroke.set_line_cap(cap);
                stroke.set_miter_limit(miter_limit);
                let mut transformed = ConvTransform::new(&mut stroke, transform);
                tessellate_path_aa_texture(&mut transformed, FillRule::NonZero)
            }
        };

        if let Some((verts, indices)) = tess {
            self.push_aa_texture(verts, indices, self.stroke_color);
        }
    }

    /// Dispatch tessellated fill triangles to the correct DrawCommand variant.
    fn push_fill_tess(&mut self, verts: Vec<[f32; 3]>, idx: Vec<u32>, transform: &TransAffine) {
        if let Some(gradient) = self.fill_linear_gradient.clone() {
            let resolution = [self.viewport.0, self.viewport.1];
            let uniforms = build_linear_gradient_uniforms(
                &gradient,
                transform,
                resolution,
                self.global_alpha as f32,
            );
            let ramp = gradient_ramp(&gradient.stops);
            self.commands.push(DrawCommand::Gradient {
                verts,
                indices: idx,
                uniforms,
                ramp,
                clip: self.current_clip(),
            });
        } else if let Some(gradient) = self.fill_radial_gradient.clone() {
            let resolution = [self.viewport.0, self.viewport.1];
            let uniforms = build_radial_gradient_uniforms(
                &gradient,
                transform,
                resolution,
                self.global_alpha as f32,
            );
            let ramp = gradient_ramp(&gradient.stops);
            self.commands.push(DrawCommand::Gradient {
                verts,
                indices: idx,
                uniforms,
                ramp,
                clip: self.current_clip(),
            });
        } else {
            self.commands.push(DrawCommand::AaSolid {
                verts,
                indices: idx,
                color: self.fill_color,
                global_alpha: self.global_alpha as f32,
                clip: self.current_clip(),
            });
        }
    }

    /// Dispatch tessellated stroke triangles to the correct DrawCommand variant.
    fn push_stroke_tess(&mut self, verts: Vec<[f32; 3]>, idx: Vec<u32>, transform: &TransAffine) {
        if let Some(gradient) = self.stroke_linear_gradient.clone() {
            let resolution = [self.viewport.0, self.viewport.1];
            let uniforms = build_linear_gradient_uniforms(
                &gradient,
                transform,
                resolution,
                self.global_alpha as f32,
            );
            let ramp = gradient_ramp(&gradient.stops);
            self.commands.push(DrawCommand::Gradient {
                verts,
                indices: idx,
                uniforms,
                ramp,
                clip: self.current_clip(),
            });
        } else if let Some(gradient) = self.stroke_radial_gradient.clone() {
            let resolution = [self.viewport.0, self.viewport.1];
            let uniforms = build_radial_gradient_uniforms(
                &gradient,
                transform,
                resolution,
                self.global_alpha as f32,
            );
            let ramp = gradient_ramp(&gradient.stops);
            self.commands.push(DrawCommand::Gradient {
                verts,
                indices: idx,
                uniforms,
                ramp,
                clip: self.current_clip(),
            });
        } else {
            self.commands.push(DrawCommand::AaSolid {
                verts,
                indices: idx,
                color: self.stroke_color,
                global_alpha: self.global_alpha as f32,
                clip: self.current_clip(),
            });
        }
    }
}

fn configure_dashes<VS: agg_rust::basics::VertexSource>(
    dash: &mut ConvDash<VS>,
    dashes: &[f64],
    dash_offset: f64,
) {
    let mut chunks = dashes.chunks_exact(2);
    for pair in &mut chunks {
        dash.add_dash(pair[0], pair[1]);
    }
    if let Some(&last) = chunks.remainder().first() {
        dash.add_dash(last, last);
    }
    dash.dash_start(dash_offset);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod circle_tests {
    use super::*;
    use agg_gui::DrawCtx;
    #[test]
    fn disjoint_circles_match_a_single_path_under_scale_clip_and_opacity() {
        let gpu = match HeadlessGpu::shared() {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("No GPU for circle readback: {error}");
                return;
            }
        };
        let mut frame = HeadlessFrame::new(gpu, 128, 96);
        let mut render = |batch: bool| {
            frame
                .try_render(Color::transparent(), |ctx| {
                    ctx.translate(8., 11.);
                    ctx.scale(2., 1.5);
                    ctx.clip_rect(6., 0., 42., 50.);
                    ctx.set_global_alpha(0.75);
                    ctx.set_fill_color(Color::rgba(0.2, 0.8, 1., 0.8));
                    let centers = [(6., 8.), (26., 24.), (44., 38.)];
                    if batch {
                        ctx.fill_disjoint_circles(&centers, 5.);
                    } else {
                        ctx.begin_path();
                        for (x, y) in centers {
                            ctx.circle(x, y, 5.);
                        }
                        ctx.fill();
                    }
                })
                .unwrap();
            frame.read_rgba().unwrap()
        };
        let expected = render(false);
        let actual = render(true);
        assert!(expected.chunks_exact(4).filter(|p| p[3] > 120).count() > 250);
        let changed = actual
            .iter()
            .zip(&expected)
            .filter(|(a, b)| a.abs_diff(**b) > 3)
            .count();
        assert!(changed < 12, "{changed} channels differ");
    }
}
