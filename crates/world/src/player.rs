use crate::World;
use glam::{IVec3, Vec3};

// Body extents relative to the center of the player's feet, in blocks.
const MIN: Vec3 = Vec3::new(-0.3, 0.0, -0.3);
const MAX: Vec3 = Vec3::new(0.3, 1.8, 0.3);

pub struct Player {
    pub feet: Vec3,
    pub grounded: bool,
    vertical_speed: f32,
}

impl Player {
    pub fn new(feet: Vec3) -> Self {
        Self {
            feet,
            grounded: false,
            vertical_speed: 0.0,
        }
    }

    pub fn eye(&self) -> Vec3 {
        self.feet + Vec3::Y * 1.62
    }

    /// Blocks touching the outside of the body are safe to place.
    pub fn overlaps(&self, block: IVec3) -> bool {
        let corner = block.as_vec3();
        self.feet.cmpgt(corner - MAX).all() && self.feet.cmplt(corner + Vec3::ONE - MIN).all()
    }

    /// Advance by `dt` seconds with a world-space movement input of length 0..1.
    pub fn step(&mut self, world: &World, movement: Vec3, jump: bool, sprint: bool, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let speed = if sprint { 7.5 } else { 4.5 };
        let velocity = movement.with_y(0.0).clamp_length_max(1.0) * speed;
        if self.grounded && jump {
            self.vertical_speed = 8.0;
        }

        // Even at terminal speed the leading face travels less than one block
        // per substep, so a thin floor cannot be skipped on a slow frame.
        let steps = (dt * 60.0).ceil() as u32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.move_axis(world, 0, velocity.x * h);
            self.move_axis(world, 2, velocity.z * h);
            self.vertical_speed = (self.vertical_speed - 24.0 * h).max(-42.0);
            self.grounded = false;
            if self.move_axis(world, 1, self.vertical_speed * h) {
                self.grounded = self.vertical_speed < 0.0;
                self.vertical_speed = 0.0;
            }
        }
    }

    fn move_axis(&mut self, world: &World, axis: usize, delta: f32) -> bool {
        if delta == 0.0 {
            return false;
        }
        self.feet[axis] += delta;
        // Inset the two perpendicular axes to avoid catching on tile seams.
        let inset = Vec3::splat(0.0001);
        let lo = (self.feet + MIN + inset).floor().as_ivec3();
        let hi = (self.feet + MAX - inset).floor().as_ivec3();
        let mut cell = lo;
        cell[axis] = if delta > 0.0 {
            (self.feet[axis] + MAX[axis]).floor() as i32
        } else {
            (self.feet[axis] + MIN[axis]).ceil() as i32 - 1
        };
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for a in lo[u]..=hi[u] {
            cell[u] = a;
            for b in lo[v]..=hi[v] {
                cell[v] = b;
                if world.solid(cell) {
                    self.feet[axis] = if delta > 0.0 {
                        cell[axis] as f32 - MAX[axis]
                    } else {
                        (cell[axis] + 1) as f32 - MIN[axis]
                    };
                    return true;
                }
            }
        }
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub block: IVec3,
    /// The outward face normal, or zero when the ray starts inside a solid.
    pub normal: IVec3,
}

/// Traverse the voxel grid in order of distance to the next grid plane.
pub fn raycast(world: &World, eye: Vec3, direction: Vec3, reach: f32) -> Option<Hit> {
    if !reach.is_finite() || reach < 0.0 {
        return None;
    }
    let dir = direction.try_normalize()?;
    let mut block = eye.floor().as_ivec3();
    let mut normal = IVec3::ZERO;
    let step = dir.signum().as_ivec3();
    let stride = dir.recip().abs();
    let mut next = Vec3::splat(f32::INFINITY);
    for axis in 0..3 {
        if dir[axis] != 0.0 {
            let plane = block[axis] + i32::from(dir[axis] > 0.0);
            next[axis] = (plane as f32 - eye[axis]) / dir[axis];
        }
    }
    while !world.solid(block) {
        let axis = next.min_position();
        if next[axis] > reach {
            return None;
        }
        block[axis] += step[axis];
        next[axis] += stride[axis];
        normal = IVec3::ZERO;
        normal[axis] = -step[axis];
    }
    Some(Hit { block, normal })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;

    #[test]
    fn falls_onto_a_single_block_then_jumps_and_lands() {
        let mut world = World::default();
        world.set(IVec3::ZERO, Block::Stone);
        let mut player = Player::new(Vec3::new(0.5, 9.0, 0.5));
        player.step(&world, Vec3::ZERO, false, false, 1.0);
        assert!(player.grounded);
        assert_eq!(player.feet.y, 1.0);
        assert!(!player.overlaps(IVec3::ZERO));
        assert!(player.overlaps(IVec3::Y));

        player.step(&world, Vec3::ZERO, true, false, 0.3);
        assert!(player.feet.y > 2.0 && !player.grounded);
        player.step(&world, Vec3::ZERO, true, false, 0.5);
        assert!(player.grounded, "cannot jump in midair");
    }

    #[test]
    fn ceiling_stops_ascent_without_grounding() {
        let mut world = World::default();
        world.set(IVec3::ZERO, Block::Stone);
        world.set(IVec3::Y * 3, Block::Stone);
        let mut player = Player::new(Vec3::new(0.5, 1.0, 0.5));
        player.step(&world, Vec3::ZERO, false, false, 0.1);
        player.step(&world, Vec3::ZERO, true, false, 0.05);
        assert!(!player.grounded);
        assert!(player.feet.y > 1.0 && player.feet.y <= 1.2);
    }

    #[test]
    fn sprints_along_a_wall_across_floor_seams() {
        let mut world = World::default();
        for z in 0..5 {
            world.set(IVec3::new(0, 0, z), Block::Stone);
            world.set(IVec3::new(-1, 1, z), Block::Stone);
        }
        let mut player = Player::new(Vec3::new(0.5, 1.0, 0.5));
        player.step(&world, Vec3::new(-1.0, 0.0, 1.0), false, true, 0.5);
        assert!(player.grounded && player.feet.z > 3.0);
        assert_eq!(player.feet.x, 0.3);
        assert!(!player.overlaps(IVec3::new(-1, 1, 3)));
    }

    #[test]
    fn ray_selects_nearest_face_within_reach_on_a_grid_line() {
        let mut world = World::default();
        let block = IVec3::new(0, 1, -3);
        world.set(block, Block::Stone);
        world.set(block - IVec3::Z, Block::Stone);
        let eye = Vec3::Y;
        assert!(raycast(&world, eye, Vec3::NEG_Z, 1.99).is_none());
        let hit = raycast(&world, eye, Vec3::NEG_Z * 5.0, 2.0).unwrap();
        assert_eq!(hit.block, block);
        assert_eq!(hit.normal, IVec3::Z);
        assert!(raycast(&world, eye, Vec3::ZERO, 10.0).is_none());
    }

    #[test]
    fn oblique_ray_gives_the_adjacent_placement_cell() {
        let mut world = World::default();
        world.set(IVec3::new(1, 2, 0), Block::Stone);
        let hit = raycast(&world, Vec3::splat(0.5), Vec3::new(1.0, 2.0, 0.0), 2.0).unwrap();
        assert_eq!(hit.block + hit.normal, IVec3::new(1, 1, 0));
    }
}
