use crate::{
    Formation, POSTER_SIZE, Pack, Planar, Pose, SHADER, Spatial, Unfold, bloom,
    mesh::{Batch, Vertex},
};
use anyhow::{Context, Result, bail};
use wgpu::{self as gpu, util::DeviceExt};

pub struct Renderer {
    pub device: gpu::Device,
    pub queue: gpu::Queue,
    pipeline: gpu::RenderPipeline,
    bloom: bloom::Bloom,
    bind: gpu::BindGroup,
    batch: Batch,
    vertices: gpu::Buffer,
    screen: Option<(gpu::Surface<'static>, gpu::SurfaceConfiguration)>,
}

impl Renderer {
    pub async fn new(
        pack: Pack,
        target: Option<gpu::SurfaceTarget<'static>>,
        size: [u32; 2],
    ) -> Result<Self> {
        Self::from_atlas(pack.atlas, target, size, false).await
    }

    /// Open the same artwork without loading a scene or a formation.
    pub async fn planar(json: &[u8], png: &[u8], size: [u32; 2]) -> Result<Self> {
        Self::planar_target(json, png, None, size).await
    }

    pub async fn planar_target(
        json: &[u8],
        png: &[u8],
        target: Option<gpu::SurfaceTarget<'static>>,
        size: [u32; 2],
    ) -> Result<Self> {
        crate::Planar::check_size(size)?;
        let atlas = atlas::Atlas::open(json, png)?;
        crate::mesh::validate_catalog(&atlas.sprites)?;
        Self::from_atlas(atlas, target, size, true).await
    }

    async fn from_atlas(
        atlas: atlas::Atlas,
        target: Option<gpu::SurfaceTarget<'static>>,
        [w, h]: [u32; 2],
        direct: bool,
    ) -> Result<Self> {
        let instance = gpu::Instance::default();
        let surface = target.map(|t| instance.create_surface(t)).transpose()?;
        let adapter = instance
            .request_adapter(&gpu::RequestAdapterOptions {
                compatible_surface: surface.as_ref(),
                ..Default::default()
            })
            .await?;
        let limits = gpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        if w.max(h) > limits.max_texture_dimension_2d {
            bail!("target {w}x{h} exceeds adapter limit");
        }
        let (device, queue) = adapter
            .request_device(&gpu::DeviceDescriptor {
                required_limits: limits,
                ..Default::default()
            })
            .await?;
        let mut format = gpu::TextureFormat::Rgba8Unorm;
        let screen = if let Some(surface) = surface {
            let mut config = surface
                .get_default_config(&adapter, w, h)
                .context("unsupported surface")?;
            config.format = surface
                .get_capabilities(&adapter)
                .formats
                .into_iter()
                .find(|f| !f.is_srgb())
                .context("unorm surface required")?;
            format = config.format;
            surface.configure(&device, &config);
            Some((surface, config))
        } else {
            None
        };
        let shader = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("silver"),
            source: gpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let attributes = gpu::vertex_attr_array![0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x2, 5 => Float32];
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: gpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[Some(gpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: gpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            fragment: Some(gpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                // Prints bypass the bloom pass, including on BGRA windows.
                targets: &[if direct { format } else { bloom::FORMAT }, bloom::FORMAT].map(
                    |format| {
                        Some(gpu::ColorTargetState {
                            format,
                            blend: Some(gpu::BlendState::ALPHA_BLENDING),
                            write_mask: gpu::ColorWrites::ALL,
                        })
                    },
                ),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let pixels = atlas.pixels;
        let texture = device.create_texture_with_data(
            &queue,
            &gpu::TextureDescriptor {
                label: Some("linear MSDF"),
                size: gpu::Extent3d {
                    width: pixels.width(),
                    height: pixels.height(),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: gpu::TextureFormat::Rgba8Unorm,
                usage: gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            gpu::util::TextureDataOrder::LayerMajor,
            &pixels,
        );
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let vertices = buffer(&device, 65536);
        let bloom = bloom::Bloom::new(&device, [w, h], format, sampler);
        Ok(Self {
            bloom,
            device,
            queue,
            pipeline,
            bind,
            batch: Batch::new(atlas.sprites),
            vertices,
            screen,
        })
    }

    fn acquire(&mut self, size: [u32; 2]) -> Result<gpu::SurfaceTexture> {
        let (surface, config) = self.screen.as_mut().context("no surface")?;
        if [config.width, config.height] != size {
            [config.width, config.height] = size;
            surface.configure(&self.device, config);
        }
        let frame = match surface.get_current_texture() {
            gpu::CurrentSurfaceTexture::Success(f) | gpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            error => bail!("surface: {error:?}"),
        };
        Ok(frame)
    }

    pub fn present_planar(&mut self, print: &crate::Planar) -> Result<()> {
        let frame = self.acquire(print.size())?;
        self.paint_planar(
            print,
            false,
            &frame.texture.create_view(&Default::default()),
        );
        self.queue.present(frame);
        Ok(())
    }

    pub fn present(&mut self, pose: &Pose, size: [u32; 2]) -> Result<()> {
        let frame = self.acquire(size)?;
        self.paint(pose, size, &frame.texture.create_view(&Default::default()));
        self.queue.present(frame);
        Ok(())
    }

    pub fn toggle_assembly(&mut self) {
        self.batch.assembled = !self.batch.assembled;
    }

    /// Route the ink attachment directly to the RGBA8 capture target.
    pub fn ink_only(&mut self) {
        assert!(self.screen.is_none());
        self.batch.ink_only = true;
    }

    pub fn paint(&mut self, pose: &Pose, size: [u32; 2], view: &gpu::TextureView) {
        self.render(size, view, self.batch.ink_only, |batch| {
            batch.build(pose, size)
        });
    }

    /// Print into a target of the saved pixel size without emission or bloom.
    pub fn paint_planar(&mut self, asset: &crate::Planar, wire: bool, view: &gpu::TextureView) {
        self.render(asset.size(), view, true, |batch| batch.planar(asset, wire));
    }

    /// Bind two independently saved assets for the native correspondence study.
    pub fn unfold(
        &mut self,
        print: Planar,
        space: &Formation,
        view: Spatial,
        order: Option<&[String]>,
    ) -> Result<Unfold> {
        Unfold::bind(&mut self.batch, print, space, view, order)
    }

    /// Offscreen RGBA replay. The print uses its own unlit pass.
    pub fn paint_unfold(&mut self, study: &Unfold, view: &gpu::TextureView) {
        let direct = study.progress() == 0. || self.batch.ink_only;
        self.render(POSTER_SIZE, view, direct, |batch| batch.unfold(study));
    }

    fn render(
        &mut self,
        size: [u32; 2],
        view: &gpu::TextureView,
        ink_only: bool,
        build: impl FnOnce(&mut Batch) -> &[Vertex],
    ) {
        self.bloom.resize(&self.device, size);
        let vertices = build(&mut self.batch);
        let bytes = bytemuck::cast_slice(vertices);
        if self.vertices.size() < bytes.len() as u64 {
            self.vertices = buffer(&self.device, bytes.len().next_power_of_two() as u64);
        }
        self.queue.write_buffer(&self.vertices, 0, bytes);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                color_attachments: &[
                    Some(bloom::attachment(
                        if ink_only {
                            view
                        } else {
                            &self.bloom.targets.ink
                        },
                        gpu::Color {
                            r: 4. / 255.,
                            g: 6. / 255.,
                            b: 11. / 255.,
                            a: 1.,
                        },
                    )),
                    Some(bloom::attachment(
                        &self.bloom.targets.emission,
                        gpu::Color::BLACK,
                    )),
                ],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        if !ink_only {
            self.bloom.finish(&mut encoder, view);
        }
        self.queue.submit([encoder.finish()]);
    }
}

fn buffer(device: &gpu::Device, size: u64) -> gpu::Buffer {
    device.create_buffer(&gpu::BufferDescriptor {
        label: None,
        size,
        usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
