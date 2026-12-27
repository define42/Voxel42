//! One indexed mesh, independent of the editable world, light maps,
//! shadow casters and multiplayer subscriptions.
use super::DrawPipeline;
use crate::{
    horizon::{Horizon, Sector},
    mesh::view::View,
};
use glam::{I64Vec2, Vec3, i64vec3};
use wgpu::*;

pub(super) struct Distant {
    pipeline: DrawPipeline,
    mesh: Horizon,
    sectors: [Sector; 8],
    vertices: Option<Buffer>,
    indices: Option<Buffer>,
}

fn upload(
    device: &Device,
    queue: &Queue,
    slot: &mut Option<Buffer>,
    usage: BufferUsages,
    data: &[u8],
) {
    let size = data.len() as u64;
    if slot.as_ref().is_none_or(|b| b.size() < size) {
        *slot = Some(device.create_buffer(&BufferDescriptor {
            label: Some("landscape rings"),
            size: size.next_power_of_two(),
            usage: usage | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    queue.write_buffer(slot.as_ref().unwrap(), 0, data);
}

impl Distant {
    pub fn new(pipeline: DrawPipeline) -> Self {
        Self {
            pipeline,
            mesh: Horizon::default(),
            sectors: Default::default(),
            vertices: None,
            indices: None,
        }
    }

    pub fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        seed: u32,
        eye: I64Vec2,
        near: i32,
        far: i32,
    ) -> Vec3 {
        if self.mesh.update(seed, eye, near, far) {
            self.sectors = self.mesh.partition();
            upload(
                device,
                queue,
                &mut self.vertices,
                BufferUsages::VERTEX,
                bytemuck::cast_slice(&self.mesh.vertices),
            );
            upload(
                device,
                queue,
                &mut self.indices,
                BufferUsages::INDEX,
                bytemuck::cast_slice(&self.mesh.indices),
            );
        }
        let delta = self.mesh.origin - eye;
        Vec3::new(far as f32, delta.x as f32, delta.y as f32)
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>, view: &View) -> u32 {
        self.pipeline.bind(pass);
        pass.set_vertex_buffer(0, self.vertices.as_ref().unwrap().slice(..));
        pass.set_index_buffer(
            self.indices.as_ref().unwrap().slice(..),
            IndexFormat::Uint16,
        );
        let origin = i64vec3(self.mesh.origin.x, 0, self.mesh.origin.y);
        let (mut start, mut end, mut count) = (0, 0, 0);
        for sector in self.sectors {
            if !view.distant(origin, sector.min, sector.max) {
                if start < end {
                    pass.draw_indexed(start..end, 0, 0..1);
                    count += end - start;
                }
                start = sector.end;
            }
            end = sector.end;
        }
        if start < end {
            pass.draw_indexed(start..end, 0, 0..1);
            count += end - start;
        }
        count / 3
    }
}
