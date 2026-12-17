use crate::{viewport::ViewportLayout, TriangleMesh};
use agg_gui_wgpu::{ssaa::SsaaFramebuffer, WgpuCustomRender, WgpuCustomRenderCtx};
use wgpu::{util::DeviceExt, *};

#[derive(Default)]
pub(crate) struct Renderer {
    gpu: Option<Gpu>,
    mesh: Option<TriangleMesh>,
    pub uniform: [[f32; 4]; 5],
}

impl Renderer {
    pub fn replace(&mut self, mesh: Option<TriangleMesh>) {
        self.mesh = mesh;
        if let Some(gpu) = &mut self.gpu {
            gpu.vertices.clear();
        }
    }
}

struct Gpu {
    generation: u64,
    format: TextureFormat,
    frame: SsaaFramebuffer,
    camera: Buffer,
    pipeline: RenderPipeline,
    group: BindGroup,
    vertices: Vec<(Buffer, u32)>,
}

impl Gpu {
    fn new(device: &Device, format: TextureFormat, generation: u64) -> Self {
        let frame = SsaaFramebuffer::new(device, 1, 1, format, true);
        let camera = device.create_buffer(&BufferDescriptor {
            label: Some("Mesh camera"),
            size: 80,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(include_wgsl!("mesh.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Mesh preview"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[VertexBufferLayout {
                    array_stride: 12,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x3],
                }],
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("shade"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Mesh uniforms"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        Self {
            generation,
            format,
            frame,
            camera,
            pipeline,
            group,
            vertices: Vec::new(),
        }
    }
}

impl WgpuCustomRender for Renderer {
    fn render(&mut self, c: WgpuCustomRenderCtx<'_>) {
        let Some(mesh) = &self.mesh else { return };
        let r = c.screen_rect;
        if ViewportLayout::new(r, c.target_size, c.parent_clip).is_none() {
            return;
        }
        if self
            .gpu
            .as_ref()
            .is_none_or(|g| g.generation != c.device_generation || g.format != c.surface_format)
        {
            self.gpu = Some(Gpu::new(c.device, c.surface_format, c.device_generation));
        }
        let g = self.gpu.as_mut().unwrap();
        if g.vertices.is_empty() {
            // Limit temporary upload memory and keep every draw triangle-aligned.
            for chunk in mesh.vertices.chunks(3 * 262144) {
                let buffer = c.device.create_buffer_init(&util::BufferInitDescriptor {
                    label: Some("Mesh triangles"),
                    contents: bytemuck::cast_slice(chunk),
                    usage: BufferUsages::VERTEX,
                });
                g.vertices.push((buffer, chunk.len() as u32));
            }
        }

        let srgb = c.surface_format.is_srgb();
        let limit = c.device.limits().max_texture_dimension_2d;
        let w = (r.width.round() as u32).clamp(1, limit);
        let h = (r.height.round() as u32).clamp(1, limit);
        let scale = if w.max(h) <= limit / 2 && w * h < 1800000 {
            2
        } else {
            1
        };
        g.frame.ensure_size(c.device, w * scale, h * scale);
        self.uniform[4][1] = srgb as u8 as f32;
        self.uniform[4][2] = scale as f32;
        c.queue
            .write_buffer(&g.camera, 0, bytemuck::cast_slice(&self.uniform));
        let bg = |n: f64| if srgb { n.powf(2.2) } else { n };
        {
            let mut pass = c.encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: g.frame.render_view(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(wgpu::Color {
                            r: bg(0.91),
                            g: bg(0.94),
                            b: bg(0.95),
                            a: 1.,
                        }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: g.frame.depth_view().unwrap(),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&g.pipeline);
            pass.set_bind_group(0, &g.group, &[]);
            for (buffer, n) in &g.vertices {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        g.frame.blit_to(
            c.device,
            c.queue,
            c.encoder,
            c.target_view,
            c.target_size,
            r,
            c.parent_clip,
            c.pipelines,
        );
    }
}

#[test]
fn preview_shader_validates() {
    let module = naga::front::wgsl::parse_str(include_str!("mesh.wgsl")).unwrap();
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap();
}
