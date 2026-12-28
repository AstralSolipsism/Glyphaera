use wgpu as gpu;

pub const SHADER: &str = include_str!("../../../shaders/bloom.wgsl");
pub const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8Unorm;

pub struct Bloom {
    down: gpu::RenderPipeline,
    composite: gpu::RenderPipeline,
    sampler: gpu::Sampler,
    pub targets: Targets,
}

pub struct Targets {
    size: [u32; 2],
    pub ink: gpu::TextureView,
    pub emission: gpu::TextureView,
    levels: Vec<(gpu::TextureView, gpu::BindGroup)>,
    combine: gpu::BindGroup,
}

impl Targets {
    fn new(
        device: &gpu::Device,
        size: [u32; 2],
        down: &gpu::RenderPipeline,
        composite: &gpu::RenderPipeline,
        sampler: &gpu::Sampler,
    ) -> Self {
        let texture = |[width, height]: [u32; 2]| {
            device
                .create_texture(&gpu::TextureDescriptor {
                    label: Some("bloom"),
                    size: gpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: gpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: gpu::TextureUsages::TEXTURE_BINDING
                        | gpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let bind = |pipeline: &gpu::RenderPipeline, views: &[&gpu::TextureView]| {
            let mut entries = vec![gpu::BindGroupEntry {
                binding: 0,
                resource: gpu::BindingResource::Sampler(sampler),
            }];
            entries.extend(
                views
                    .iter()
                    .enumerate()
                    .map(|(i, view)| gpu::BindGroupEntry {
                        binding: i as u32 + 1,
                        resource: gpu::BindingResource::TextureView(view),
                    }),
            );
            device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("bloom"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        let ink = texture(size);
        let emission = texture(size);
        let mut levels = Vec::new();
        let mut extent = size;
        let mut inputs = vec![&ink];
        let mut prev = &emission;
        let views = [(); 5].map(|_| {
            extent = extent.map(|n| n.div_ceil(2));
            texture(extent)
        });
        for view in &views {
            levels.push((view.clone(), bind(down, &[prev])));
            inputs.push(view);
            prev = view;
        }
        let combine = bind(composite, &inputs);
        Self {
            size,
            ink,
            emission,
            levels,
            combine,
        }
    }
}

impl Bloom {
    pub fn new(
        device: &gpu::Device,
        size: [u32; 2],
        format: gpu::TextureFormat,
        sampler: gpu::Sampler,
    ) -> Self {
        let shader = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("bloom"),
            source: gpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = |name, format| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: None,
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some("fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(gpu::FragmentState {
                    module: &shader,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    targets: &[Some(gpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: gpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let down = pipeline("down", FORMAT);
        let composite = pipeline("composite", format);
        let targets = Targets::new(device, size, &down, &composite, &sampler);
        Self {
            down,
            composite,
            sampler,
            targets,
        }
    }

    pub fn resize(&mut self, device: &gpu::Device, size: [u32; 2]) {
        if size != self.targets.size {
            self.targets = Targets::new(device, size, &self.down, &self.composite, &self.sampler);
        }
    }

    pub fn finish(&self, encoder: &mut gpu::CommandEncoder, output: &gpu::TextureView) {
        let mut draw =
            |pipeline: &gpu::RenderPipeline, bind: &gpu::BindGroup, view: &gpu::TextureView| {
                let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                    color_attachments: &[Some(attachment(view, gpu::Color::BLACK))],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            };
        for (view, bind) in &self.targets.levels {
            draw(&self.down, bind, view);
        }
        draw(&self.composite, &self.targets.combine, output);
    }
}

pub fn attachment(
    view: &gpu::TextureView,
    clear: gpu::Color,
) -> gpu::RenderPassColorAttachment<'_> {
    gpu::RenderPassColorAttachment {
        view,
        resolve_target: None,
        depth_slice: None,
        ops: gpu::Operations {
            load: gpu::LoadOp::Clear(clear),
            store: gpu::StoreOp::Store,
        },
    }
}
