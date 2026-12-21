use crate::{HORIZONTAL_LIMIT, MAX_Y, MIN_Y, World};
use glam::{I64Vec3, Vec3};

/// An exact voxel address and a fraction in [0, 1) on each axis. Even a
/// double cannot distinguish adjacent blocks at the far ends of an i64 world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    pub block: I64Vec3,
    pub offset: Vec3,
}

impl From<Vec3> for Position {
    // For positions close to spawn. Never convert a distant block to floats.
    fn from(value: Vec3) -> Self {
        Self::new(I64Vec3::ZERO, value)
    }
}

impl Position {
    pub fn is_valid(self) -> bool {
        let horizontal = -HORIZONTAL_LIMIT..=HORIZONTAL_LIMIT;
        horizontal.contains(&self.block.x)
            && horizontal.contains(&self.block.z)
            // Standing and jumping on the highest block is legal.
            && (MIN_Y..=MAX_Y + 4).contains(&self.block.y)
            && self.offset.cmpge(Vec3::ZERO).all()
            && self.offset.cmplt(Vec3::ONE).all()
    }

    pub fn relative_to(self, origin: I64Vec3) -> Vec3 {
        self.block.saturating_sub(origin).as_vec3() + self.offset
    }

    pub fn new(block: I64Vec3, local: Vec3) -> Self {
        let delta = local.floor();
        // Tiny negative offsets may round up to exactly 1 when normalized.
        let offset = local - delta;
        let carry = offset.floor();
        Self {
            block: block + delta.as_i64vec3() + carry.as_i64vec3(),
            offset: offset - carry,
        }
    }
}

// Body extents relative to the center of the player's feet, in blocks.
const MIN: Vec3 = Vec3::new(-0.3, 0.0, -0.3);
const MAX: Vec3 = Vec3::new(0.3, 1.8, 0.3);

pub struct Player {
    pub feet: Position,
    pub grounded: bool,
    vertical_speed: f32,
}

impl Player {
    pub fn new(feet: impl Into<Position>) -> Self {
        Self {
            feet: feet.into(),
            grounded: false,
            vertical_speed: 0.0,
        }
    }

    pub fn eye(&self) -> Position {
        Position::new(self.feet.block, self.feet.offset + Vec3::Y * 1.62)
    }

    /// Blocks touching the outside of the body are safe to place.
    pub fn overlaps(&self, block: I64Vec3) -> bool {
        let feet = self.feet.relative_to(block);
        feet.cmpgt(-MAX).all() && feet.cmplt(Vec3::ONE - MIN).all()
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
        // Resolve contacts in the frame of the current block. Rebase after
        // every axis so walking across seams preserves fractional movement.
        let mut local = self.feet.offset;
        local[axis] += delta;
        // Inset the two perpendicular axes to avoid catching on tile seams.
        let inset = Vec3::splat(0.0001);
        let lo = (local + MIN + inset).floor().as_i64vec3();
        let hi = (local + MAX - inset).floor().as_i64vec3();
        let mut cell = lo;
        cell[axis] = if delta > 0.0 {
            (local[axis] + MAX[axis]).floor() as i64
        } else {
            (local[axis] + MIN[axis]).ceil() as i64 - 1
        };
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for a in lo[u]..=hi[u] {
            cell[u] = a;
            for b in lo[v]..=hi[v] {
                cell[v] = b;
                if world.solid(self.feet.block + cell) {
                    local[axis] = if delta > 0.0 {
                        cell[axis] as f32 - MAX[axis]
                    } else {
                        (cell[axis] + 1) as f32 - MIN[axis]
                    };
                    self.feet = Position::new(self.feet.block, local);
                    return true;
                }
            }
        }
        self.feet = Position::new(self.feet.block, local);
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub block: I64Vec3,
    /// The outward face normal, or zero when the ray starts inside a solid.
    pub normal: I64Vec3,
}

/// Traverse the voxel grid in order of distance to the next grid plane.
pub fn raycast(
    world: &World,
    eye: impl Into<Position>,
    direction: Vec3,
    reach: f32,
) -> Option<Hit> {
    if !reach.is_finite() || reach < 0.0 {
        return None;
    }
    let dir = direction.try_normalize()?;
    let eye = eye.into();
    let mut block = eye.block;
    let mut normal = I64Vec3::ZERO;
    let step = dir.signum().as_i64vec3();
    let stride = dir.recip().abs();
    let mut next = Vec3::splat(f32::INFINITY);
    for axis in 0..3 {
        if dir[axis] != 0.0 {
            let plane = if dir[axis] > 0. { 1. } else { 0. };
            next[axis] = (plane - eye.offset[axis]) / dir[axis];
        }
    }
    while !world.solid(block) {
        let axis = next.min_position();
        if next[axis] > reach {
            return None;
        }
        block[axis] = block[axis].checked_add(step[axis])?;
        next[axis] += stride[axis];
        normal = I64Vec3::ZERO;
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
        world.set(I64Vec3::ZERO, Block::Stone);
        let mut player = Player::new(Vec3::new(0.5, 9.0, 0.5));
        player.step(&world, Vec3::ZERO, false, false, 1.0);
        assert!(player.grounded);
        assert_eq!(player.feet.relative_to(I64Vec3::ZERO).y, 1.0);
        assert!(!player.overlaps(I64Vec3::ZERO));
        assert!(player.overlaps(I64Vec3::Y));

        player.step(&world, Vec3::ZERO, true, false, 0.3);
        assert!(player.feet.relative_to(I64Vec3::ZERO).y > 2.0 && !player.grounded);
        player.step(&world, Vec3::ZERO, true, false, 0.5);
        assert!(player.grounded, "cannot jump in midair");
    }

    #[test]
    fn ceiling_stops_ascent_without_grounding() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::Stone);
        world.set(I64Vec3::Y * 3, Block::Stone);
        let mut player = Player::new(Vec3::new(0.5, 1.0, 0.5));
        player.step(&world, Vec3::ZERO, false, false, 0.1);
        player.step(&world, Vec3::ZERO, true, false, 0.05);
        assert!(!player.grounded);
        assert!(
            player.feet.relative_to(I64Vec3::ZERO).y > 1.0
                && player.feet.relative_to(I64Vec3::ZERO).y <= 1.2
        );
    }

    #[test]
    fn sprints_along_a_wall_across_floor_seams() {
        let mut world = World::default();
        for z in 0..5 {
            world.set(I64Vec3::new(0, 0, z), Block::Stone);
            world.set(I64Vec3::new(-1, 1, z), Block::Stone);
        }
        let mut player = Player::new(Vec3::new(0.5, 1.0, 0.5));
        player.step(&world, Vec3::new(-1.0, 0.0, 1.0), false, true, 0.5);
        assert!(player.grounded && player.feet.relative_to(I64Vec3::ZERO).z > 3.0);
        assert_eq!(player.feet.relative_to(I64Vec3::ZERO).x, 0.3);
        assert!(!player.overlaps(I64Vec3::new(-1, 1, 3)));
    }

    #[test]
    fn ray_selects_nearest_face_within_reach_on_a_grid_line() {
        let mut world = World::default();
        let block = I64Vec3::new(0, 1, -3);
        world.set(block, Block::Stone);
        world.set(block - I64Vec3::Z, Block::Stone);
        let eye = Vec3::Y;
        assert!(raycast(&world, eye, Vec3::NEG_Z, 1.99).is_none());
        let hit = raycast(&world, eye, Vec3::NEG_Z * 5.0, 2.0).unwrap();
        assert_eq!(hit.block, block);
        assert_eq!(hit.normal, I64Vec3::Z);
        assert!(raycast(&world, eye, Vec3::ZERO, 10.0).is_none());
    }

    #[test]
    fn oblique_ray_gives_the_adjacent_placement_cell() {
        let mut world = World::default();
        world.set(I64Vec3::new(1, 2, 0), Block::Stone);
        let hit = raycast(&world, Vec3::splat(0.5), Vec3::new(1.0, 2.0, 0.0), 2.0).unwrap();
        assert_eq!(hit.block + hit.normal, I64Vec3::new(1, 1, 0));
    }

    #[test]
    fn movement_and_targeting_are_invariant_beyond_double_precision() {
        for origin in [
            I64Vec3::ZERO,
            I64Vec3::new(1 << 60, MIN_Y, -(1 << 60)),
            I64Vec3::new(-HORIZONTAL_LIMIT + 10, MAX_Y, HORIZONTAL_LIMIT - 10),
        ] {
            let mut world = World::default();
            for x in -2..=3 {
                world.set(origin + I64Vec3::X * x, Block::Stone);
            }
            let start = Position {
                block: origin + I64Vec3::Y,
                offset: Vec3::new(0.75, 0., 0.5),
            };
            let mut player = Player::new(start);
            player.step(&world, Vec3::X, false, false, 0.25);
            assert!(player.grounded && player.feet.is_valid());
            assert!(
                player
                    .feet
                    .relative_to(origin)
                    .abs_diff_eq(Vec3::new(1.875, 1., 0.5), 1e-5)
            );
            let hit = raycast(&world, player.eye(), Vec3::NEG_Y, 2.).unwrap();
            assert_eq!(hit.block, origin + I64Vec3::X);
            assert_eq!(hit.normal, I64Vec3::Y);
            assert!(player.overlaps(hit.block + hit.normal));
            player.step(&world, Vec3::NEG_X, false, false, 0.5);
            assert_eq!(player.feet.block, origin + I64Vec3::new(-1, 1, 0));
            assert!(
                player
                    .feet
                    .relative_to(origin)
                    .abs_diff_eq(Vec3::new(-0.375, 1., 0.5), 1e-5)
            );
        }
    }

    #[test]
    fn invalid_positions_and_extreme_separation_are_handled() {
        let mut a = Position {
            block: I64Vec3::X * HORIZONTAL_LIMIT,
            offset: Vec3::splat(0.5),
        };
        let b = -a.block;
        assert!(a.is_valid());
        assert!(!Player::new(a).overlaps(b));
        assert!(a.relative_to(b).x > 1e18);
        a.offset.x = 1.;
        assert!(!a.is_valid());
        a.offset.x = f32::NAN;
        assert!(!a.is_valid());
        a.offset = Vec3::ZERO;
        a.block.x = i64::MIN;
        assert!(!a.is_valid());
    }
}
