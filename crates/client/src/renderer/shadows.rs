//! One depth-only pass over three independent regions of a 2D texture.
//! Off-screen terrain can cast a shadow into the camera's view.
use super::{Batch, Chunk, DEPTH, Explorer, OFFSET_STRIDE, Vertex, image, offset_buffer};
use crate::{
    cascade::{COUNT, Cascades, TILE, Uniforms},
    mesh::view::View,
};
use glam::{I64Vec2, I64Vec3, Vec3, i64vec3};
use std::collections::HashMap;
use voxel42_world::{SIDE, player::Position};
use wgpu::*;

pub(super) struct Scene<'a> {
    pub eye: Position,
    pub sun: Vec3,
    pub radius: f32,
    pub revision: u64,
    pub columns: &'a HashMap<I64Vec2, Vec<Chunk>>,
    pub players: &'a HashMap<u32, Explorer>,
    pub monsters: &'a super::monsters::Monsters,
    pub indices: &'a Buffer,
}

#[derive(PartialEq)]
struct Key {
    origin: I64Vec3,
    sun: Vec3,
    radius: f32,
    revision: u64,
}

pub(super) struct Shadows {
    pub view: TextureView,
    pub sampler: Sampler,
    pipeline: RenderPipeline,
    group: BindGroup,
    matrices: Buffer,
    offsets: Buffer,
    cache: Option<(Key, Uniforms)>,
}

impl Shadows {
    pub fn new(device: &Device) -> Self {
        let view = device
            .create_texture(&image(
                TILE * COUNT as u32,
                TILE,
                DEPTH,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            ))
            .create_view(&Default::default());
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("sun shadow comparison"),
            compare: Some(CompareFunction::LessEqual),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });
        let shader = device.create_shader_module(include_wgsl!("shadow.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("sun shadow depth"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("shadow"),
                compilation_options: Default::default(),
                buffers: &[
                    VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &vertex_attr_array![0 => Float32x3],
                    },
                    VertexBufferLayout {
                        array_stride: OFFSET_STRIDE,
                        step_mode: VertexStepMode::Instance,
                        attributes: &vertex_attr_array![1 => Float32x4],
                    },
                ],
            },
            primitive: PrimitiveState {
                cull_mode: Some(Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Less),
                stencil: Default::default(),
                // Move stored depths away from the light, particularly on
                // grazing faces where neighboring texels differ the most.
                bias: DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.,
                },
            }),
            multisample: MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let matrices = device.create_buffer(&BufferDescriptor {
            label: Some("sun shadow projections"),
            size: (COUNT * 64) as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("sun shadow projections"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: matrices.as_entire_binding(),
            }],
        });
        Self {
            view,
            sampler,
            pipeline,
            group,
            matrices,
            offsets: offset_buffer(device, 128),
            cache: None,
        }
    }

    pub fn update<'a>(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        scene: Scene<'a>,
    ) -> Uniforms {
        let key = Key {
            origin: scene.eye.block,
            sun: scene.sun,
            radius: scene.radius,
            revision: scene.revision,
        };
        if let Some((previous, uniforms)) = &self.cache
            && *previous == key
        {
            return *uniforms;
        }
        let maps = Cascades::new(key.origin, key.sun, key.radius);
        let uniforms = maps.uniforms();
        queue.write_buffer(
            &self.matrices,
            0,
            bytemuck::cast_slice(&uniforms[..4 * COUNT]),
        );

        // The entire atlas is based on the integer eye. Test against each
        // light frustum without applying the camera's horizontal draw radius.
        let eye = Position {
            block: key.origin,
            offset: Vec3::ZERO,
        };
        let mut batches = Vec::new();
        let mut offsets = Vec::new();
        let mut ends = [0; COUNT];
        for (i, clip) in maps.clips.into_iter().enumerate() {
            let view = View::new(eye, clip, f32::INFINITY);
            let mut add = |batch: &'a Batch, origin| {
                if let Some((_, offset)) = view.visible(batch.bounds, origin) {
                    batches.push(batch);
                    offsets.push(offset.extend(i as f32).to_array());
                }
            };
            for (column, chunks) in scene.columns {
                for chunk in chunks {
                    if let Some(batch) = &chunk.terrain {
                        add(
                            batch,
                            Position {
                                block: i64vec3(column.x, chunk.y, column.y) * SIDE,
                                offset: Vec3::ZERO,
                            },
                        );
                    }
                }
            }
            for explorer in scene.players.values() {
                add(&explorer.batch, explorer.feet);
            }
            for (batch, feet) in scene.monsters.batches() {
                add(batch, feet);
            }
            ends[i] = batches.len();
        }

        // Reuse the renderer's 16-byte instance stride. The fourth float
        // selects the projection, so all three cascades share one upload.
        const { assert!(OFFSET_STRIDE == size_of::<[f32; 4]>() as u64) };
        if offsets.len() as u64 * OFFSET_STRIDE > self.offsets.size() {
            self.offsets = offset_buffer(device, offsets.len() as u64);
        }
        if !offsets.is_empty() {
            queue.write_buffer(&self.offsets, 0, bytemuck::cast_slice(&offsets));
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("cascaded sun shadows"),
            color_attachments: &[],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &self.view,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_index_buffer(scene.indices.slice(..), IndexFormat::Uint32);
        let mut start = 0;
        for (i, end) in ends.into_iter().enumerate() {
            let x = i as u32 * TILE;
            pass.set_viewport(x as f32, 0., TILE as f32, TILE as f32, 0., 1.);
            pass.set_scissor_rect(x, 0, TILE, TILE);
            for (j, batch) in batches[start..end].iter().enumerate() {
                let byte_offset = (start + j) as u64 * OFFSET_STRIDE;
                pass.set_vertex_buffer(1, self.offsets.slice(byte_offset..));
                batch.draw(&mut pass, 1);
            }
            start = end;
        }
        self.cache = Some((key, uniforms));
        uniforms
    }
}
