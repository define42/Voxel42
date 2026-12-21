//! One low-resolution view of sunlit air, independent of the scene's HDR
//! format. Each channel records a separate interval of the viewing ray.
//! Surfaces and water can resolve the intervals at their own distances.
use super::{DrawPipeline, image, shadows::Shadows};
use glam::{I64Vec3, Vec3};
use wgpu::*;

#[derive(PartialEq)]
pub(super) struct View {
    pub block: I64Vec3,
    pub offset: Vec3,
    pub front: Vec3,
    pub aspect: f32,
    pub sun: Vec3,
    pub radius: f32,
    pub revision: u64,
}

pub(super) struct Air {
    pub view: TextureView,
    pub filter: Sampler,
    pass: DrawPipeline,
    cached: Option<View>,
}

impl Air {
    pub fn new(device: &Device, shader: &ShaderModule, camera: &Buffer, shadows: &Shadows) -> Self {
        let format = TextureFormat::Rgba8Unorm;
        let view = device
            .create_texture(&image(
                256,
                144,
                format,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            ))
            .create_view(&Default::default());
        let filter = device.create_sampler(&SamplerDescriptor {
            label: Some("light shaft interpolation"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("volumetric lighting"),
            layout: None,
            vertex: VertexState {
                module: shader,
                entry_point: Some("air_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: shader,
                entry_point: Some("air_fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("air and shadow atlas"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::TextureView(&shadows.view),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: BindingResource::Sampler(&shadows.sampler),
                },
            ],
        });
        Self {
            view,
            filter,
            pass: DrawPipeline { pipeline, group },
            cached: None,
        }
    }

    pub fn update(&mut self, encoder: &mut CommandEncoder, view: View) {
        // The integral depends on the interpolated camera as well as all
        // shadow casters. Cloud motion and exposure do not change it.
        if self.cached.as_ref() == Some(&view) {
            return;
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("integrate light in air"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.pass.bind(&mut pass);
        pass.draw(0..3, 0..1);
        self.cached = Some(view);
    }
}
