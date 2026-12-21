//! Keep one fixed-topology GPU allocation per visible creature. Origins
//! track movement every frame even when we reuse a distant pose.
use super::{
    Batch, Chunk, Device, HashMap, I64Vec2, Monster, Position, Queue, Vec3, Vertex, chunk_of, mesh,
};

struct Creature {
    batch: Batch,
    feet: Position,
    kind: u8,
    variant: u8,
    projectile: bool,
    pose: [f32; 5],
    distance: f32,
    pace: f32,
    moved: bool,
    seen: bool,
}

#[derive(Default)]
pub(super) struct Monsters {
    pub current: Vec<Monster>,
    live: HashMap<u32, Creature>,
    scratch: Vec<Vertex>,
    last_pose: f32,
    last_far_pose: f32,
}

// Group updates across the whole roster so a distant wingbeat or turn
// invalidates the shadow atlas at most once per animation interval.
fn interval(last: &mut f32, now: f32, hz: f32) -> Option<f32> {
    let dt = now - *last;
    if (0. ..1. / hz).contains(&dt) {
        return None;
    }
    *last = now;
    Some(dt.max(0.))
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
        let close_tick = interval(&mut self.last_pose, time, 24.);
        let far_tick = interval(&mut self.last_far_pose, time, 8.);
        let mut changed = false;
        for &m in &self.current {
            let delta = m.feet.relative_to(eye.block) - eye.offset;
            // Terrain and atmospheric fade use horizontal distance. Keep
            // space for a wing intersecting the edge of the visible area.
            if m.kind > 2 || delta.with_y(0.).length_squared() > (radius + 2.).powi(2) {
                continue;
            }
            let key = chunk_of(m.feet.block);
            if !columns.contains_key(&I64Vec2::new(key.x, key.z)) {
                continue;
            }
            if let Some(rig) = self.live.get_mut(&m.id)
                && rig.kind == m.kind
                && rig.variant == m.variant
                && rig.projectile == m.projectile
            {
                rig.seen = true;
                let step = m.feet.relative_to(rig.feet.block) - rig.feet.offset;
                rig.feet = m.feet;
                if !m.projectile && m.health > 0 {
                    let distance = step.with_y(0.).length().min(1.);
                    rig.distance = (rig.distance + distance) % (std::f32::consts::TAU * 10.);
                    rig.pace = rig.pace.max((distance * 24.).min(1.));
                } else {
                    rig.pace = 0.;
                }
                let close = delta.length_squared() <= 24. * 24.;
                rig.moved |= step != Vec3::ZERO;
                if close || far_tick.is_some() {
                    changed |= std::mem::take(&mut rig.moved);
                }
                let Some(dt) = (if close { close_tick } else { far_tick }) else {
                    continue;
                };
                // Skip distant breathing and all idle motion on corpses.
                // Distant shots keep the same trail while their origin moves.
                let pose = [m.yaw, m.attack, m.hurt, rig.pace, f32::from(m.health)];
                let moving = if m.projectile {
                    close
                } else {
                    m.health > 0 && (close || m.kind == 2 || rig.pace > 0.)
                };
                if !moving && rig.pose == pose {
                    continue;
                }
                rig.pose = pose;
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
                        variant: m.variant,
                        projectile: m.projectile,
                        pose: [m.yaw, m.attack, m.hurt, 0., f32::from(m.health)],
                        distance: 0.,
                        pace: 0.,
                        moved: false,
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
