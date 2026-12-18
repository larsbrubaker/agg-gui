//! Dual depth peeling for an untextured mesh. Like MatterCAD, alternate two
//! pairs of depth textures, accumulating the nearest and farthest layer each
//! round. The last round needs no new depths. WebGL uses separate blend passes.
use super::{color_attachment, color_target, depth_attachment, draw, pipeline};
use crate::peel::{get_iteration_count, BACK_ACCUM_BLEND, FRONT_ACCUM_BLEND};
use wgpu::*;

struct Pair {
    views: [TextureView; 2],
    group: BindGroup,
}

struct Targets {
    size: (u32, u32),
    depth: [Pair; 2],
    accum: Pair,
}

pub(super) struct Peeler {
    layout: BindGroupLayout,
    seed: [RenderPipeline; 2],
    narrow: [RenderPipeline; 2],
    colors: Vec<([bool; 2], RenderPipeline)>,
    resolve: RenderPipeline,
    targets: Option<Targets>,
}

impl Peeler {
    pub fn new(device: &Device, shader: &ShaderModule, format: TextureFormat, both: bool) -> Self {
        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            ty,
            visibility: if binding == 0 {
                ShaderStages::VERTEX_FRAGMENT
            } else {
                ShaderStages::FRAGMENT
            },
            count: None,
        };
        // Depth32Float as unfilterable float with a nearest sampler works
        // on WebGL2 as well as WebGPU (no shadow sampler or depth loads).
        let texture = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("Peel range"),
            entries: &[
                entry(
                    0,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, texture),
                entry(2, texture),
                entry(3, BindingType::Sampler(SamplerBindingType::NonFiltering)),
            ],
        });
        let pl = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let depth = |entry| {
            [CompareFunction::Less, CompareFunction::Greater]
                .map(|cmp| pipeline(device, shader, Some(&pl), entry, &[], Some(cmp)))
        };
        let masks: &[[bool; 2]] = if both {
            &[[true, true]]
        } else {
            &[[true, false], [false, true]]
        };
        let colors = masks
            .iter()
            .map(|&mask| {
                let targets = std::array::from_fn::<_, 2, _>(|i| {
                    mask[i].then(|| {
                        color_target(
                            TextureFormat::Rgba16Float,
                            Some([FRONT_ACCUM_BLEND, BACK_ACCUM_BLEND][i]),
                        )
                    })
                });
                (
                    mask,
                    pipeline(device, shader, Some(&pl), "peel", &targets, None),
                )
            })
            .collect();
        let resolve = pipeline(
            device,
            shader,
            Some(&pl),
            "resolve",
            &[Some(format.into())],
            None,
        );
        Self {
            layout,
            seed: depth("seed"),
            narrow: depth("narrow"),
            colors,
            resolve,
            targets: None,
        }
    }

    pub fn resize(&mut self, device: &Device, camera: &Buffer, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let sampler = device.create_sampler(&SamplerDescriptor::default());
        let pair = |format| {
            let views = std::array::from_fn(|_| {
                device
                    .create_texture(&TextureDescriptor {
                        label: Some("Mesh peel"),
                        size: Extent3d {
                            width: size.0,
                            height: size.1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: TextureDimension::D2,
                        format,
                        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            });
            let group = device.create_bind_group(&BindGroupDescriptor {
                layout: &self.layout,
                label: None,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: camera.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&views[0]),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::TextureView(&views[1]),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::Sampler(&sampler),
                    },
                ],
            });
            Pair { views, group }
        };
        self.targets = Some(Targets {
            size,
            depth: std::array::from_fn(|_| pair(TextureFormat::Depth32Float)),
            accum: pair(TextureFormat::Rgba16Float),
        });
    }

    pub fn render(
        &self,
        encoder: &mut CommandEncoder,
        dest: &TextureView,
        vertices: &[(Buffer, u32)],
        layers: i32,
    ) {
        let t = self.targets.as_ref().expect("resize before render");
        for i in 0..get_iteration_count(layers.min(64)) as usize {
            let current = &t.depth[i % 2];
            let previous = &t.depth[1 - i % 2];
            let pipelines = if i == 0 { &self.seed } else { &self.narrow };
            for (j, pipeline) in pipelines.iter().enumerate() {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    depth_stencil_attachment: Some(depth_attachment(
                        &current.views[j],
                        [1., 0.][j],
                        StoreOp::Store,
                    )),
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &previous.group, &[]);
                draw(&mut pass, vertices);
            }
            for (mask, pipeline) in &self.colors {
                let attachments = std::array::from_fn::<_, 2, _>(|j| {
                    mask[j].then(|| {
                        let load = if i == 0 {
                            LoadOp::Clear([Color::BLACK, Color::TRANSPARENT][j])
                        } else {
                            LoadOp::Load
                        };
                        color_attachment(&t.accum.views[j], load)
                    })
                });
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    color_attachments: &attachments,
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &current.group, &[]);
                draw(&mut pass, vertices);
            }
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(color_attachment(dest, LoadOp::Clear(Color::BLACK)))],
            ..Default::default()
        });
        pass.set_pipeline(&self.resolve);
        pass.set_bind_group(0, &t.accum.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
