//! Keep one fixed-topology GPU allocation per nearby creature. Pose meshes
//! at 24 Hz, but translate their origins at the display frame rate.
use super::{
    Batch, Chunk, Device, HashMap, I64Vec2, Monster, Position, Queue, Vec3, Vertex, chunk_of, mesh,
};

struct Creature {
    batch: Batch,
    feet: Position,
    kind: u8,
    distance: f32,
    pace: f32,
    seen: bool,
}

#[derive(Default)]
pub(super) struct Monsters {
    pub current: Vec<Monster>,
    live: HashMap<u32, Creature>,
    scratch: Vec<Vertex>,
    last_pose: f32,
}

impl Monsters {
    pub fn batches(&self) -> impl Iterator<Item = (&Batch, Position)> {
        self.live.values().map(|m| (&m.batch, m.feet))
    }

    pub fn animate(
        &mut self,
        device: &Device,
        queue: &Queue,
        eye: Position,
        radius: f32,
        time: f32,
        columns: &HashMap<I64Vec2, Vec<Chunk>>,
    ) -> bool {
        let dt = time - self.last_pose;
        let pose = !(0. ..1. / 24.).contains(&dt);
        if pose {
            self.last_pose = time;
        }
        let mut changed = false;
        for &m in &self.current {
            let delta = m.feet.relative_to(eye.block) - eye.offset;
            if m.health == 0 || m.kind > 2 || delta.length_squared() > (radius + 2.).powi(2) {
                continue;
            }
            let key = chunk_of(m.feet.block);
            if !columns.contains_key(&I64Vec2::new(key.x, key.z)) {
                continue;
            }
            if let Some(rig) = self.live.get_mut(&m.id)
                && rig.kind == m.kind
            {
                rig.seen = true;
                let step = m.feet.relative_to(rig.feet.block) - rig.feet.offset;
                rig.feet = m.feet;
                let distance = step.with_y(0.).length().min(1.);
                rig.distance = (rig.distance + distance) % (std::f32::consts::TAU * 10.);
                rig.pace = rig.pace.max((distance * 24.).min(1.));
                changed |= step != Vec3::ZERO;
                if !pose {
                    continue;
                }
                mesh::monster::build(&mut self.scratch, m, time, rig.distance, rig.pace);
                rig.pace = (rig.pace - dt * 4.).max(0.);
                debug_assert_eq!(rig.batch.indices as usize, self.scratch.len() / 4 * 6);
                rig.batch.bounds = super::Bounds::from_vertices(&self.scratch);
                queue.write_buffer(&rig.batch.buffer, 0, bytemuck::cast_slice(&self.scratch));
            } else {
                mesh::monster::build(&mut self.scratch, m, time, 0., 0.);
                self.live.insert(
                    m.id,
                    Creature {
                        batch: Batch::upload(device, &self.scratch),
                        feet: m.feet,
                        kind: m.kind,
                        distance: 0.,
                        pace: 0.,
                        seen: true,
                    },
                );
            }
            changed = true;
        }
        let before = self.live.len();
        self.live.retain(|_, m| std::mem::take(&mut m.seen));
        changed || before != self.live.len()
    }
}
