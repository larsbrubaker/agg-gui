//! GPU resources for one preview. Allocate the extra targets only while peeling.
use crate::{viewport::ViewportLayout, RenderOptions, TriangleMesh};
use agg_gui_wgpu::{ssaa::SsaaFramebuffer, WgpuCustomRender, WgpuCustomRenderCtx};
use wgpu::{util::DeviceExt, *};

mod transparency;
use transparency::Peeler;

const SOURCE: &str = concat!(
    crate::lighting_wgsl!(),
    crate::peel_wgsl!(),
    crate::resolve_peel_wgsl!(),
    include_str!("mesh.wgsl")
);
type Uniform = [[f32; 4]; 19];

#[derive(Default)]
pub(crate) struct Renderer {
    gpu: Option<Gpu>,
    mesh: Option<TriangleMesh>,
    pub uniform: Uniform,
    pub options: RenderOptions,
}

impl Renderer {
    pub fn release_gpu(&mut self) {
        self.gpu = None;
    }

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
    shader: ShaderModule,
    solid: RenderPipeline,
    blended: RenderPipeline,
    group: BindGroup,
    peel: Option<Peeler>,
    vertices: Vec<(Buffer, u32)>,
}

fn pipeline(
    device: &Device,
    module: &ShaderModule,
    layout: Option<&PipelineLayout>,
    entry: &str,
    targets: &[Option<ColorTargetState>],
    depth: Option<CompareFunction>,
) -> RenderPipeline {
    let fullscreen = entry == "resolve";
    let vertex = [VertexBufferLayout {
        array_stride: 12,
        step_mode: VertexStepMode::Vertex,
        attributes: &vertex_attr_array![0=>Float32x3],
    }];
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(entry),
        layout,
        vertex: VertexState {
            module,
            entry_point: Some(if fullscreen { "fullscreen" } else { "vertex" }),
            compilation_options: Default::default(),
            buffers: if fullscreen { &[] } else { &vertex },
        },
        fragment: (entry != "seed").then_some(FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets,
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
        depth_stencil: depth.map(|compare| DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(compare),
            stencil: Default::default(),
            bias: Default::default(),
        }),
    })
}

fn color_target(format: TextureFormat, blend: Option<BlendState>) -> ColorTargetState {
    ColorTargetState {
        format,
        blend,
        write_mask: ColorWrites::ALL,
    }
}

impl Gpu {
    fn new(device: &Device, format: TextureFormat, generation: u64) -> Self {
        let frame = SsaaFramebuffer::new(device, 1, 1, format, true);
        let camera = device.create_buffer(&BufferDescriptor {
            label: Some("Mesh camera"),
            size: size_of::<Uniform>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Mesh preview"),
            source: ShaderSource::Wgsl(SOURCE.into()),
        });
        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("Mesh uniforms"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let solid = pipeline(
            device,
            &shader,
            Some(&layout),
            "shade",
            &[Some(format.into())],
            Some(CompareFunction::Less),
        );
        let blended = pipeline(
            device,
            &shader,
            Some(&layout),
            "shade",
            &[Some(color_target(format, Some(BlendState::ALPHA_BLENDING)))],
            None,
        );
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Mesh uniforms"),
            layout: &bgl,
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
            shader,
            solid,
            blended,
            group,
            peel: None,
            vertices: Vec::new(),
        }
    }
}

fn draw(pass: &mut RenderPass<'_>, vertices: &[(Buffer, u32)]) {
    for (buffer, n) in vertices {
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..*n, 0..1);
    }
}

fn color_attachment(view: &TextureView, load: LoadOp<Color>) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load,
            store: StoreOp::Store,
        },
    }
}

fn depth_attachment(
    view: &TextureView,
    clear: f32,
    store: StoreOp,
) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations {
            load: LoadOp::Clear(clear),
            store,
        }),
        stencil_ops: None,
    }
}

impl WgpuCustomRender for Renderer {
    fn render(&mut self, mut c: WgpuCustomRenderCtx<'_>) {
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
        let transparent = self.options.color[3] < 1.;
        let peeling = transparent && self.options.peel_layers > 0;
        let requested = self.options.anti_aliasing.factor().unwrap_or_else(|| {
            if c.adapter.is_some_and(|a| {
                let info = a.get_info();
                info.device_type == DeviceType::Cpu || info.backend == Backend::Gl
            }) {
                1
            } else {
                3
            }
        });
        // Colour + depth, and for peeling four depth and two half-float targets.
        let bytes = u64::from(w) * u64::from(h) * if peeling { 40 } else { 8 };
        let scale = (2..=requested)
            .rev()
            .find(|&s| w.max(h) <= limit / s && bytes * u64::from(s * s) <= 256 * 1024 * 1024)
            .unwrap_or(1);
        g.frame.ensure_size(c.device, w * scale, h * scale);
        self.uniform[8][1] = srgb as u8 as f32;
        self.uniform[8][2] = scale as f32;
        c.queue
            .write_buffer(&g.camera, 0, bytemuck::cast_slice(&self.uniform));
        if peeling {
            let both = c
                .downlevel
                .is_some_and(|d| d.flags.contains(DownlevelFlags::INDEPENDENT_BLEND));
            let peel = g
                .peel
                .get_or_insert_with(|| Peeler::new(c.device, &g.shader, g.format, both));
            peel.resize(c.device, &g.camera, g.frame.size());
            peel.render(
                c.encoder,
                g.frame.render_view(),
                &g.vertices,
                self.options.peel_layers,
            );
        } else {
            g.peel = None;
            let [r, g_bg, b] = self.options.background.map(|value| {
                let n = f64::from(value);
                match (srgb, n <= 0.04045) {
                    (false, _) => n,
                    (true, true) => n / 12.92,
                    (true, false) => ((n + 0.055) / 1.055).powf(2.4),
                }
            });
            let clear = Color {
                r,
                g: g_bg,
                b,
                a: 1.,
            };
            let mut pass = c.encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(color_attachment(
                    g.frame.render_view(),
                    LoadOp::Clear(clear),
                ))],
                depth_stencil_attachment: (!transparent)
                    .then(|| depth_attachment(g.frame.depth_view().unwrap(), 1., StoreOp::Discard)),
                ..Default::default()
            });
            pass.set_pipeline(if transparent { &g.blended } else { &g.solid });
            pass.set_bind_group(0, &g.group, &[]);
            draw(&mut pass, &g.vertices);
        }
        g.frame.blit_downsample_in(&mut c, scale);
    }
}

#[test]
fn preview_shader_validates() {
    let module = naga::front::wgsl::parse_str(SOURCE).unwrap();
    use naga::back::glsl;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap();
    let options = glsl::Options {
        version: glsl::Version::Embedded {
            version: 300,
            is_webgl: true,
        },
        ..Default::default()
    };
    for entry in &module.entry_points {
        let pipeline = glsl::PipelineOptions {
            shader_stage: entry.stage,
            entry_point: entry.name.clone(),
            multiview: None,
        };
        glsl::Writer::new(
            &mut String::new(),
            &module,
            &info,
            &options,
            &pipeline,
            Default::default(),
        )
        .and_then(|mut writer| writer.write())
        .unwrap_or_else(|e| panic!("{} failed WebGL shader translation: {e}", entry.name));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn overlapping_layers_on_gpu() {
    use agg_gui_wgpu::{HeadlessFrame, HeadlessGpu};
    let Ok(gpu) = HeadlessGpu::shared() else {
        eprintln!("Skipping GPU readback because no headless adapter is available");
        return;
    };
    let mut frame = HeadlessFrame::new(gpu, 64, 64);
    let mut viewer = crate::MeshViewer::default();
    let mut vertices = vec![];
    for z in [0.2, -0.2, 0.0] {
        vertices.extend([[-1., -1., z], [1., -1., z], [0., 1., z]]);
    }
    viewer.set_mesh(Some(TriangleMesh::new(vertices).unwrap()));
    viewer.camera.orientation = glam::Quat::IDENTITY;
    viewer.options.lighting = None;
    viewer.options.color = [0., 0., 0., 0.5];
    let mut pixel = |layers| {
        viewer.options.peel_layers = layers;
        frame
            .try_render(agg_gui::Color::from_rgb8(255, 0, 0), |ctx| {
                assert!(viewer.paint(ctx, agg_gui::Rect::new(0., 0., 64., 64.)));
            })
            .unwrap();
        frame.read_rgba().unwrap()[4 * (32 * 64 + 32)]
    };
    // Black at half opacity over a 91% red background. Two layers leave
    // one quarter of the background, a third leaves one eighth.
    assert!(pixel(2).abs_diff(58) < 4);
    assert!(pixel(6).abs_diff(29) < 4);
    assert!(pixel(0) < 100);

    // The opaque and peeled paths must share the same light rig.
    let mut render = |alpha: f32| {
        viewer.options.color = [0.3, 0.7, 0.8, alpha];
        viewer.options.lighting = Some(Default::default());
        viewer.options.peel_layers = 6;
        frame
            .try_render(agg_gui::Color::from_rgb8(255, 0, 0), |ctx| {
                assert!(viewer.paint(ctx, agg_gui::Rect::new(0., 0., 64., 64.)));
            })
            .unwrap();
        frame.read_rgba().unwrap()[4 * (32 * 64 + 32)]
    };
    assert!(render(1.).abs_diff(render(0.99)) < 4);
}
