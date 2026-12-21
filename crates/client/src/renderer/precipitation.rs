//! Composite translucent particles after tone mapping, retaining opaque
//! and water depth. This also works on devices using RGBM scene buffers.
use super::{DEPTH, DrawPipeline, Position, World};
use crate::precipitation::{Footprint, MAX_CELLS};
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

const PARTICLES: u32 = 10;

pub(super) struct Precipitation {
    pass: DrawPipeline,
    corners: Buffer,
    instances: Buffer,
    footprint: Footprint,
}

impl Precipitation {
    pub fn new(
        device: &Device,
        shader: &ShaderModule,
        camera: &Buffer,
        format: TextureFormat,
    ) -> Self {
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("snow and rain"),
            layout: None,
            vertex: VertexState {
                module: shader,
                entry_point: Some("precipitation_vertex"),
                compilation_options: Default::default(),
                buffers: &[
                    VertexBufferLayout {
                        array_stride: size_of::<[f32; 2]>() as u64,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &vertex_attr_array![0=>Float32x2],
                    },
                    VertexBufferLayout {
                        array_stride: size_of::<[f32; 4]>() as u64,
                        step_mode: VertexStepMode::Instance,
                        attributes: &vertex_attr_array![1=>Float32x4],
                    },
                ],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: shader,
                entry_point: Some("precipitation_fragment"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("precipitation camera"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        let quad = [
            [-1f32, -1.],
            [1., -1.],
            [-1., 1.],
            [1., -1.],
            [1., 1.],
            [-1., 1.],
        ];
        let corners = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("precipitation quads"),
            contents: bytemuck::cast_slice(&quad.repeat(PARTICLES as usize)),
            usage: BufferUsages::VERTEX,
        });
        let instances = device.create_buffer(&BufferDescriptor {
            label: Some("precipitation shelter heights"),
            size: (MAX_CELLS * size_of::<[f32; 4]>()) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pass: DrawPipeline { pipeline, group },
            corners,
            instances,
            footprint: Footprint::default(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        encoder: &mut CommandEncoder,
        queue: &Queue,
        view: &TextureView,
        depth: &TextureView,
        world: &World,
        eye: Position,
        revision: u64,
    ) -> u32 {
        let changed = self.footprint.refresh(world, eye.block, revision);
        let cells = &self.footprint.cells;
        if cells.is_empty() {
            return 0;
        }
        if changed {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(cells));
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("precipitation"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        self.pass.bind(&mut pass);
        pass.set_vertex_buffer(0, self.corners.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.draw(0..6 * PARTICLES, 0..cells.len() as u32);
        2 * PARTICLES * cells.len() as u32
    }
}
