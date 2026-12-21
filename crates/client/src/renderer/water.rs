//! Draw only the nearest water surface, reading the already rendered world
//! for refraction. This works in linear light even with packed RGBM targets.
use super::{Batch, DEPTH, DrawPipeline, OFFSET_STRIDE, image};
use wgpu::*;

pub(super) struct Water {
    surface: DrawPipeline,
    background: DrawPipeline,
    targets: Option<Targets>,
    format: TextureFormat,
}

struct Targets {
    scene: TextureView,
    depth: TextureView,
    background: BindGroup,
    surface: BindGroup,
}

impl Water {
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        camera: &Buffer,
        surface: DrawPipeline,
        format: TextureFormat,
    ) -> Self {
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("underwater background"),
            layout: None,
            vertex: VertexState {
                module: shader,
                entry_point: Some("background_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: shader,
                entry_point: Some("background_fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("underwater camera"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        Self {
            surface,
            background: DrawPipeline { pipeline, group },
            targets: None,
            format,
        }
    }

    pub fn resize(&mut self) {
        self.targets = None;
    }

    pub fn scene(
        &mut self,
        device: &Device,
        config: &SurfaceConfiguration,
        distance: &TextureView,
        depth: &TextureView,
    ) -> &TextureView {
        let targets = self.targets.get_or_insert_with(|| {
            let scene = device
                .create_texture(&image(
                    config.width,
                    config.height,
                    self.format,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                ))
                .create_view(&Default::default());
            let inputs = |pipeline: &DrawPipeline| {
                device.create_bind_group(&BindGroupDescriptor {
                    label: Some("opaque scene and depth"),
                    layout: &pipeline.pipeline.get_bind_group_layout(1),
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(&scene),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(distance),
                        },
                    ],
                })
            };
            Targets {
                surface: inputs(&self.surface),
                background: inputs(&self.background),
                scene,
                depth: depth.clone(),
            }
        });
        &targets.scene
    }

    pub fn draw(
        &self,
        encoder: &mut CommandEncoder,
        output: &TextureView,
        indices: &Buffer,
        (offsets, start): (&Buffer, u64),
        batches: &[(&Batch, super::Origin)],
        depth_store: StoreOp,
    ) -> u32 {
        let targets = self.targets.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("water"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Load,
                    store: depth_store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        self.background.bind(&mut pass);
        pass.set_bind_group(1, &targets.background, &[]);
        pass.draw(0..3, 0..1);
        self.surface.bind(&mut pass);
        pass.set_bind_group(1, &targets.surface, &[]);
        pass.set_index_buffer(indices.slice(..), IndexFormat::Uint32);
        let mut triangles = 0;
        for (i, (batch, _)) in batches.iter().enumerate() {
            pass.set_vertex_buffer(1, offsets.slice((start + i as u64) * OFFSET_STRIDE..));
            batch.draw(&mut pass, 1);
            triangles += batch.indices / 3;
        }
        triangles
    }
}
