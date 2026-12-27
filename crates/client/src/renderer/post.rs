//! Draw the world offscreen, extract bright light at quarter resolution, then
//! composite the glow and tone map just before presenting to the canvas.
use super::image;
use wgpu::*;

pub(super) fn scene_format(hdr: bool) -> TextureFormat {
    if hdr {
        TextureFormat::Rgba16Float
    } else {
        // RGBM stores radiance up to 16 on WebGL without a float color target.
        TextureFormat::Rgba8Unorm
    }
}

pub(super) struct Post {
    pub(super) scene: TextureView,
    bloom: Vec<Step>,
    composite: BindGroup,
    effects: Effects,
}

struct Step {
    pipeline: RenderPipeline,
    inputs: BindGroup,
    output: TextureView,
}

struct Effects {
    hdr: bool,
    srgb: bool,
    settings: Buffer,
    sampler: Sampler,
    extract: RenderPipeline,
    reduce: RenderPipeline,
    expand: RenderPipeline,
    present: RenderPipeline,
}

impl Post {
    pub(super) fn new(device: &Device, config: &SurfaceConfiguration, hdr: bool) -> Self {
        let shader = device.create_shader_module(include_wgsl!("post.wgsl"));
        let pipeline = |entry, format: TextureFormat| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some("fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let format = scene_format(hdr);
        let effects = Effects {
            hdr,
            srgb: config.format.is_srgb(),
            settings: device.create_buffer(&BufferDescriptor {
                label: Some("exposure and output settings"),
                size: 32,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            sampler: device.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            }),
            extract: pipeline("extract", format),
            reduce: pipeline("reduce", format),
            expand: pipeline("expand", format),
            present: pipeline("present", config.format),
        };
        let (scene, bloom, composite) = effects.targets(device, config);
        Self {
            scene,
            bloom,
            composite,
            effects,
        }
    }

    pub(super) fn resize(&mut self, device: &Device, config: &SurfaceConfiguration) {
        (self.scene, self.bloom, self.composite) = self.effects.targets(device, config);
    }

    pub(super) fn draw(
        &self,
        encoder: &mut CommandEncoder,
        queue: &Queue,
        view: &TextureView,
        antialias: bool,
        bloom: bool,
        exposure: f32,
    ) {
        let settings = [
            exposure,
            if bloom { 0.16 } else { 0. },
            f32::from(!self.effects.hdr),
            f32::from(self.effects.srgb),
            f32::from(antialias),
            // Round the uniform block to a full vec4 for WebGL.
            0.,
            0.,
            0.,
        ];
        queue.write_buffer(&self.effects.settings, 0, bytemuck::cast_slice(&settings));
        if bloom {
            for step in &self.bloom {
                draw(encoder, &step.pipeline, &step.inputs, &step.output);
            }
        }
        draw(encoder, &self.effects.present, &self.composite, view);
    }
}

impl Effects {
    fn targets(
        &self,
        device: &Device,
        config: &SurfaceConfiguration,
    ) -> (TextureView, Vec<Step>, BindGroup) {
        let target = |scale| {
            let desc = image(
                config.width.div_ceil(scale),
                config.height.div_ceil(scale),
                scene_format(self.hdr),
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            );
            device
                .create_texture(&desc)
                .create_view(&Default::default())
        };
        let bind =
            |pipeline: &RenderPipeline, source: &TextureView, detail: Option<&TextureView>| {
                let mut entries = vec![
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(source),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&self.sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: self.settings.as_entire_binding(),
                    },
                ];
                if let Some(view) = detail {
                    entries.push(BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(view),
                    });
                }
                device.create_bind_group(&BindGroupDescriptor {
                    label: Some("post-processing inputs"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries,
                })
            };
        let mut steps = Vec::new();
        let mut step = |pipeline: &RenderPipeline, scale, source: &TextureView, detail| {
            let output = target(scale);
            steps.push(Step {
                pipeline: pipeline.clone(),
                inputs: bind(pipeline, source, detail),
                output: output.clone(),
            });
            output
        };
        let scene = target(1);
        // Accumulate both a tight halo near the source and a broad glow.
        // Each output is distinct, so a pass never samples its own attachment.
        let bright = step(&self.extract, 4, &scene, None);
        let near = step(&self.reduce, 8, &bright, None);
        let middle = step(&self.reduce, 16, &near, None);
        let far = step(&self.reduce, 32, &middle, None);
        let wide = step(&self.expand, 16, &far, Some(&middle));
        let glow = step(&self.expand, 8, &wide, Some(&near));
        let composite = bind(&self.present, &scene, Some(&glow));
        (scene, steps, composite)
    }
}

fn draw(
    encoder: &mut CommandEncoder,
    pipeline: &RenderPipeline,
    inputs: &BindGroup,
    output: &TextureView,
) {
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("post-processing"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: output,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(Color::BLACK),
                store: StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, inputs, &[]);
    pass.draw(0..3, 0..1);
}
