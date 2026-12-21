//! One shelter height and one stable particle seed per nearby XZ cell.
//! Falling, drift and fading run on the GPU between terrain changes.
use glam::{I64Vec3, i64vec3};
use voxel42_world::{MIN_Y, World, noise};

const RADIUS: i64 = 13;
pub(crate) const MAX_CELLS: usize = (2 * RADIUS + 1).pow(2) as usize;

#[derive(Default)]
pub(crate) struct Footprint {
    cached: Option<(I64Vec3, u64)>,
    pub cells: Vec<[f32; 4]>,
}

impl Footprint {
    pub fn refresh(&mut self, world: &World, eye: I64Vec3, revision: u64) -> bool {
        if self.cached == Some((eye, revision)) {
            return false;
        }
        self.cached = Some((eye, revision));
        self.cells.clear();
        for dz in -RADIUS..=RADIUS {
            for dx in -RADIUS..=RADIUS {
                if dx * dx + dz * dz > (RADIUS + 1).pow(2) {
                    continue;
                }
                let (x, z) = (eye.x + dx, eye.z + dz);
                let top = world.surface_y(x, z).map_or(MIN_Y, |y| y + 1) - eye.y;
                // The shader wraps a 16-block vertical span around the eye.
                if top >= 9 {
                    continue;
                }
                // Keep 24 exactly representable bits after hashing the
                // original 64-bit coordinates, independent of the observer.
                let seed = noise(i64vec3(x, 0, z)) >> 8;
                self.cells
                    .push([dx as f32, top as f32, dz as f32, seed as f32]);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::{Block, HORIZONTAL_LIMIT};

    fn cell(map: &Footprint, x: f32) -> Option<[f32; 4]> {
        map.cells.iter().find(|c| c[0] == x && c[2] == 0.).copied()
    }

    #[test]
    fn roofs_keep_particles_above_interior_spaces_and_edits_reopen_them() {
        let eye = i64vec3(3, 5, -12);
        let mut world = World::default();
        let mut map = Footprint::default();
        world.set(eye - I64Vec3::Y * 2, Block::STONE);
        world.set(eye + I64Vec3::Y * 2, Block::STONE);
        world.set(eye + i64vec3(1, 100, 0), Block::STONE);
        assert!(map.refresh(&world, eye, 1));
        assert!(!map.refresh(&world, eye, 1));
        assert_eq!(cell(&map, 0.).unwrap()[1], 3.);
        assert!(cell(&map, 1.).is_none());
        world.set(eye + I64Vec3::Y * 2, Block::AIR);
        assert!(map.refresh(&world, eye, 2));
        assert_eq!(cell(&map, 0.).unwrap()[1], -1.);
    }

    #[test]
    fn nearby_observers_share_the_same_drops_at_world_limits() {
        let mut map = Footprint::default();
        let world = World::default();
        for sign in [-1, 1] {
            let eye = i64vec3(sign * (HORIZONTAL_LIMIT - 1), 0, -sign * HORIZONTAL_LIMIT);
            assert!(map.refresh(&world, eye, 0));
            let seed = cell(&map, 0.).unwrap()[3];
            assert_ne!(cell(&map, 1.).unwrap()[3], seed);
            assert!(map.refresh(&world, eye + I64Vec3::X, 0));
            assert_eq!(cell(&map, -1.).unwrap()[3], seed);
            assert!(map.cells.len() <= MAX_CELLS);
        }
    }
}
