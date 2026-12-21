//! Version 1 of the seeded landscape. Generation only reads world coordinates
//! and the seed, never the load order or contents of neighboring columns.
use super::{Block, FLOOR, SIDE, World, noise};
use glam::{I64Vec2, I64Vec3, Vec3, i64vec2, i64vec3, vec3};

/// Players start on opposite sides of the gap at z = 2 through 6.
pub fn spawn(opposite: bool) -> Vec3 {
    vec3(0.5, 6., if opposite { -1.5 } else { 10.5 })
}

impl World {
    pub fn seeded(seed: u32) -> Self {
        Self {
            seed: Some(seed),
            ..Self::default()
        }
    }

    /// Check the original spot first, then the rest of the same bank. A player
    /// might have tunneled through the floor or built a roof above the spawn.
    pub fn safe_spawn(&self, opposite: bool) -> Vec3 {
        let home = spawn(opposite);
        let z = home.z.floor() as i64;
        let clear = |p: I64Vec3| {
            self.solid(p) && !self.solid(p + I64Vec3::Y) && !self.solid(p + 2 * I64Vec3::Y)
        };
        for x in [0, 1, -1, 2, -2, 3, -3] {
            if clear(i64vec3(x, 5, z)) {
                return home + Vec3::X * x as f32;
            }
        }
        for dz in 0..=12 {
            for x in -12..=12 {
                let col_z = z + if opposite { -dz } else { dz };
                if let Some(y) = self.surface_y(x, col_z) {
                    return vec3(x as f32 + 0.5, (y + 1) as f32, col_z as f32 + 0.5);
                }
            }
        }
        home
    }

    pub fn load_column(&mut self, column: I64Vec2) {
        let Some(seed) = self.seed else { return };
        // Even the outermost halo needs room for roots and branches beyond
        // the column. Reject invalid chunk coordinates before multiplication.
        const LIMIT: i64 = (i64::MAX - 64) / SIDE;
        if self.is_loaded(column) || column.min_element() < -LIMIT || column.max_element() > LIMIT {
            return;
        }
        let terrain = Terrain(seed);
        let origin = column * SIDE;
        // Compute heights once, then fill entire chunks in contiguous memory.
        let surface: [(i64, i64); (SIDE * SIDE) as usize] = std::array::from_fn(|i| {
            let i = i as i64;
            let p = origin + i64vec2(i % SIDE, i / SIDE);
            let soil = 1 + (terrain.hash(p, 41) % 2) as i64;
            (terrain.height(p), soil)
        });
        let max_y = surface.iter().map(|s| s.0).max().unwrap();
        for cy in FLOOR.div_euclid(SIDE)..=max_y.div_euclid(SIDE) {
            let chunk = self.chunk_mut(i64vec3(column.x, cy, column.y));
            for (layer, row) in chunk.chunks_exact_mut(surface.len()).enumerate() {
                let y = cy * SIDE + layer as i64;
                for (voxel, &(height, soil)) in row.iter_mut().zip(&surface) {
                    *voxel = match height - y {
                        ..0 => Block::AIR,
                        0 if height < 0 => Block::SAND,
                        0 => Block::GRASS,
                        depth if depth <= soil => Block::SOIL,
                        _ if y == 0 || y == -2 => Block::SAND,
                        _ => Block::STONE,
                    };
                }
            }
        }
        terrain.decorate(origin, |p, block| {
            if (origin.x..origin.x + SIDE).contains(&p.x)
                && (origin.y..origin.y + SIDE).contains(&p.z)
                && !self.solid(p)
            {
                self.set(p, block);
            }
        });
        // Player edits take precedence over terrain and decorations, even if a
        // change targets a high, otherwise empty chunk or removes a tree.
        if let Some(edits) = self.edits.remove(&column) {
            for (&p, &block) in &edits {
                self.set(p, block);
            }
            self.edits.insert(column, edits);
        }
    }
}

struct Terrain(u32);

impl Terrain {
    fn hash(&self, p: I64Vec2, channel: i64) -> u32 {
        noise(i64vec3(p.x, channel ^ i64::from(self.0 as i32), p.y))
    }

    /// Interpolate between lattice points with integer smoothstep weights.
    /// Keeping 8 fractional bits makes voxel heights identical on native and WASM.
    fn sample(&self, p: I64Vec2, period: i64) -> i64 {
        let grid = p.div_euclid(I64Vec2::splat(period));
        let local = p.rem_euclid(I64Vec2::splat(period));
        let ease = |q| {
            let t = q * 256 / period;
            t * t * (768 - 2 * t) / 65536
        };
        let row = |offset| {
            let at = |x| (self.hash(grid + i64vec2(x, offset), period) & 511) as i64 - 256;
            mix(at(0), at(1), ease(local.x))
        };
        mix(row(0), row(1), ease(local.y))
    }

    fn height(&self, p: I64Vec2) -> i64 {
        // Beyond 128 blocks the spawn valley has no effect. Clamp only these
        // distances to avoid overflow in the blend and valley formulas.
        let x = p.x.abs().min(128);
        let z = (p.y - 4).abs().min(128);
        // Broad rolling uplands with occasional sharp rocky ridges.
        let highland = (self.sample(p, 32) + 35).max(0);
        let hills = 6
            + (self.sample(p, 64) * 7
                + self.sample(p, 16) * 4
                + self.sample(p, 8) * 2
                + self.sample(p, 4)
                + highland * highland / 15)
                / 256;

        // Ease the two riverbanks into the surrounding landscape. The ravine
        // extends beyond the crossing, meandering and narrowing at the ends.
        let blend = ((x - 6).max(z - 9) * 16).clamp(0, 256);
        let peaks = (11 - (x - 15).abs() - (z - 42).abs() / 2).max(0);
        let valley = 7 + x / 2 + z / 7 + (z - 52).max(0);
        let mut h = mix(5, (hills + peaks).min(valley), blend);
        if x < 36 {
            let bend = self.sample(i64vec2(p.x, 0), 12) * (x - 4).max(0) / 1152;
            let bank = (p.y - 4 - bend).abs();
            let cut = if x <= 3 || bank <= 1 {
                12
            } else {
                11 + self.sample(p, 6) / 85
            };
            if bank == 2 && (4..=6).contains(&x) && p.x.signum() == (p.y - 4).signum() {
                h -= 1 + (self.hash(p, 31) % 2) as i64;
            } else if bank <= 2 {
                h -= cut.min(36 - x);
            } else if bank == 3 && x > 4 {
                h -= (self.sample(p, 4) / 48).clamp(0, 36 - x);
            }
        }
        h.max(FLOOR + 2)
    }

    fn decorate(&self, origin: I64Vec2, mut put: impl FnMut(I64Vec3, Block)) {
        // Include roots beyond every edge. Branches that cross a column
        // boundary are generated identically on both sides, then clipped.
        const CELL: i64 = 9;
        let lo = (origin - 5).div_euclid(I64Vec2::splat(CELL));
        let hi = (origin + SIDE + 4).div_euclid(I64Vec2::splat(CELL));
        for bank in [1, 7] {
            for x in [-3, -2, 2, 3] {
                let p = i64vec2(x, bank);
                let height = (self.hash(p, 0) % 3) as i64;
                for layer in 0..height {
                    put(
                        i64vec3(x, 4 - layer, if bank == 1 { 2 } else { 6 }),
                        Block::MOSS,
                    );
                }
            }
        }
        let mut feature = |p: I64Vec2, h, color| {
            if p.cmplt(origin - 5).any() || p.cmpge(origin + SIDE + 5).any() {
                return;
            }
            let root = i64vec3(p.x, self.height(p) + 1, p.y);
            if h == 0 {
                outcrop(root, &mut put);
            } else {
                tree(root, h, color, &mut put);
            }
        };
        // Framing trees and crystal markers leave both bridge approaches open.
        for (x, z, h, color) in [
            (-10, 0, 6, Block::AMBER),
            (11, -3, 5, Block::RED),
            (10, 10, 6, Block::AMBER),
            (-11, 12, 5, Block::RED),
            (-5, 8, 0, Block::STONE),
            (5, 0, 0, Block::STONE),
        ] {
            feature(i64vec2(x, z), h, color);
        }
        for gx in lo.x..=hi.x {
            for gz in lo.y..=hi.y {
                let grid = i64vec2(gx, gz);
                let n = self.hash(grid, 91);
                let p = grid * CELL + i64vec2(2 + (n % 5) as i64, 2 + (n / 5 % 5) as i64);
                // Keep a meadow on both banks and a narrow line of sight toward the sun.
                let meadow = p.x.abs() < 13 && (p.y - 4).abs() < 23;
                let clearing = (p.y - 4).abs() < 65 && (p.x + p.y / 12).abs() < 10;
                if meadow || clearing || self.height(p) < 1 {
                    continue;
                }
                let kind = (n >> 8) % 10;
                if kind <= 2 {
                    continue;
                }
                let color = match kind {
                    3 => Block::MOSS,
                    4..=6 => Block::RED,
                    _ => Block::AMBER,
                };
                let h = if kind == 9 {
                    0
                } else {
                    4 + ((n >> 16) % 3) as i64
                };
                feature(p, h, color);
            }
        }
    }
}

fn mix(a: i64, b: i64, weight: i64) -> i64 {
    a + ((b - a) * weight) / 256
}

fn outcrop(root: I64Vec3, put: &mut impl FnMut(I64Vec3, Block)) {
    for (x, z, height) in [(0, 0, 3), (-1, 0, 1), (0, 1, 1), (1, 0, 2)] {
        for y in -2..height {
            put(
                root + i64vec3(x, y, z),
                if y == 2 { Block::CRYSTAL } else { Block::STONE },
            );
        }
    }
}

fn tree(root: I64Vec3, height: i64, color: Block, put: &mut impl FnMut(I64Vec3, Block)) {
    for y in 0..=height {
        put(root + I64Vec3::Y * y, Block::WOOD);
    }
    let top = root + I64Vec3::Y * height;
    for (x, z) in [(-1, 0), (1, 1), (0, -1)] {
        put(top + i64vec3(x, -1, z), Block::WOOD);
        put(top + i64vec3(2 * x, 0, 2 * z), Block::WOOD);
    }
    for (x, y, z, radius) in [(-2, 0, 0, 2), (2, 0, 2, 2), (0, 0, -2, 2), (0, 2, 0, 3)] {
        let center = top + i64vec3(x, y, z);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                for dy in -1..=1 {
                    let p = center + i64vec3(dx, dy, dz);
                    let n = noise(p);
                    if dx * dx + dz * dz + 2 * dy * dy <= radius * radius + (n % 4) as i64 {
                        let leaf = match (color, dy) {
                            (Block::AMBER, -1) if !n.is_multiple_of(3) => Block::RED,
                            (Block::RED, 1) if n.is_multiple_of(4) => Block::AMBER,
                            _ => color,
                        };
                        put(p, leaf);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Player, raycast};
    use crate::{HORIZONTAL_LIMIT, MAX_Y, MIN_Y, chunk_of, in_bounds};
    use glam::Vec3Swizzles;

    #[test]
    fn existing_seeded_surfaces_keep_the_same_blocks() {
        // Fingerprints from the original 32-bit generator, including trees.
        for (seed, column, expected) in [
            (42, i64vec2(0, 0), 0xd0f5_8527_daf9_ef39),
            (u32::MAX, i64vec2(-62_500, 62_499), 0x6f9b_ff4f_8ecf_872c),
            (74_890, i64vec2(2718, -3141), 0xd817_7492_0485_b121),
        ] {
            let mut world = World::seeded(seed);
            world.load_column(column);
            let mut signature = 0u64;
            for y in -16..32 {
                for z in 0..SIDE {
                    for x in 0..SIDE {
                        let p = i64vec3(column.x * SIDE + x, y, column.y * SIDE + z);
                        signature = signature
                            .wrapping_mul(31)
                            .wrapping_add(u64::from(world.get(p).raw()));
                    }
                }
            }
            assert_eq!(signature, expected);
        }
    }

    #[test]
    fn full_height_remains_sparse_and_edits_survive_eviction_far_from_spawn() {
        assert_eq!(MAX_Y - MIN_Y + 1, 65_536);
        let mut world = World::seeded(42);
        let top = i64vec3(HORIZONTAL_LIMIT, MAX_Y, -HORIZONTAL_LIMIT);
        let bottom = top.with_y(MIN_Y);
        let column = chunk_of(top).xz();
        world.load_column(column);
        let baseline = world.chunks().count();
        assert!((1..=5).contains(&baseline));
        assert_eq!(world.get(bottom), Block::STONE);
        assert_eq!(world.get(top), Block::AIR);
        assert!((MIN_Y..FLOOR).all(|y| world.solid(bottom.with_y(y))));
        assert_eq!(world.chunks().count(), baseline);
        for outside in [
            top + I64Vec3::Y,
            bottom - I64Vec3::Y,
            top + I64Vec3::X,
            bottom - I64Vec3::Z,
            I64Vec3::MIN,
        ] {
            assert!(!in_bounds(outside));
            world.set_edit(outside, Block::WOOD);
        }
        assert!(world.edits.is_empty());
        let crystal = Block::new(Block::CRYSTAL.id(), 31, 23).unwrap();
        world.set_edit(top, crystal);
        world.set_edit(bottom, Block::AIR);
        assert_eq!(world.chunks().count(), baseline + 2);
        world.unload_column(column);
        assert_eq!(world.chunks().count(), 0);
        world.load_column(column);
        assert_eq!(world.get(top), crystal);
        assert!(world.solid(top));
        assert_eq!(world.surface_y(top.x, top.z), Some(MAX_Y));
        assert_eq!(world.get(top - I64Vec3::X), Block::AIR);
        assert_eq!(world.get(bottom), Block::AIR);
        assert_eq!(world.get(bottom - I64Vec3::X), Block::STONE);
        assert_eq!(world.get(bottom - I64Vec3::Y), Block::AIR);
        assert_eq!(world.chunks().count(), baseline + 2);
    }

    #[test]
    fn every_editable_level_survives_a_round_trip_in_one_column() {
        let mut world = World::seeded(42);
        let p = i64vec3((1 << 60) + 3, 0, -(1 << 61) + 8);
        let column = chunk_of(p).xz();
        let material = |y| if y % 2 == 0 { Block::AIR } else { Block::WOOD };
        world.load_column(column);
        for y in MIN_Y..=MAX_Y {
            world.set_edit(p.with_y(y), material(y));
        }
        assert_eq!(world.column_keys(column).count(), 4096);
        world.unload_column(column);
        assert_eq!(world.chunks().count(), 0);
        world.load_column(column);
        for y in MIN_Y..=MAX_Y {
            assert_eq!(world.get(p.with_y(y)), material(y));
        }
    }

    #[test]
    fn surface_descends_into_implicit_rock_after_mining() {
        let mut world = World::seeded(42);
        world.load_column(I64Vec2::ZERO);
        let top = world.surface_y(0, 10).unwrap();
        for y in (FLOOR..=top).rev() {
            world.set_edit(i64vec3(0, y, 10), Block::AIR);
        }
        assert_eq!(world.surface_y(0, 10), Some(FLOOR - 1));
    }

    #[test]
    fn digging_exposes_virtual_rock_across_chunk_seams() {
        let mut world = World::seeded(42);
        let hole = i64vec3(-16, -32, 0);
        world.set_edit(hole, Block::AIR);
        // Load the neighbors before the hole, then reload them in isolation.
        let faces = I64Vec3::AXES.map(|axis| hole - axis);
        for p in faces {
            world.load_column(chunk_of(p).xz());
        }
        for p in faces {
            let key = chunk_of(p);
            let column = key.xz();
            world.unload_column(column);
            assert_eq!(world.column_keys(column).count(), 0);
            world.load_column(column);
            assert!(world.column_keys(column).any(|k| k == key));
            assert!(!world.chunks.contains_key(&key));
            assert!(world.blocks(key).any(|(q, b)| q == p && b == Block::STONE));
        }
        assert_eq!(world.get(hole), Block::AIR);
        world.set_edit(hole - I64Vec3::X, Block::AIR);
        let key = chunk_of(hole - I64Vec3::X);
        assert_eq!(world.column_keys(key.xz()).filter(|k| *k == key).count(), 1);
        assert_eq!(world.get(hole - 2 * I64Vec3::X), Block::STONE);
    }

    #[test]
    fn high_words_affect_generation_and_chunk_arithmetic_stays_in_range() {
        let p = i64vec3(3, -23, -8);
        for axis in I64Vec3::AXES {
            assert_ne!(noise(p), noise(p + axis * (1_i64 << 32)));
        }
        let mut world = World::seeded(u32::MAX);
        for x in [-HORIZONTAL_LIMIT, 0, HORIZONTAL_LIMIT] {
            for z in [-HORIZONTAL_LIMIT, 0, HORIZONTAL_LIMIT] {
                let column = chunk_of(i64vec3(x, 0, z)).xz();
                world.load_column(column);
                assert!(world.solid(i64vec3(x, FLOOR, z)));
            }
        }
        world.load_column(I64Vec2::MIN);
        world.load_column(I64Vec2::MAX);
        assert_eq!(world.loaded_columns().count(), 9);
    }

    #[test]
    fn seed_and_coordinates_fully_determine_the_map() {
        let keys = [i64vec2(-1, -1), i64vec2(-1, 0), i64vec2(-62500, 62499)];
        let mut a = World::seeded(u32::MAX);
        let mut b = World::seeded(u32::MAX);
        let mut c = World::seeded(42);
        for col in keys {
            a.load_column(col);
            c.load_column(col);
        }
        let pristine = a.chunks.clone();
        assert_ne!(pristine, c.chunks);
        for col in keys.into_iter().rev() {
            b.load_column(col);
            a.unload_column(col);
        }
        assert_eq!(pristine, b.chunks);
        assert!(a.chunks.is_empty() && a.columns.is_empty());
        for col in keys {
            a.load_column(col);
        }
        assert_eq!(pristine, a.chunks);
        // A crown rooted on the z=0 side continues across the seam.
        for z in [-1, 0] {
            assert!(matches!(
                a.get(i64vec3(-10, 14, z)),
                Block::AMBER | Block::RED
            ));
        }
    }

    #[test]
    fn replay_changes_above_below_and_before_residency() {
        let mut world = World::seeded(42);
        let col = i64vec2(-1, 0);
        let (top, bottom, soil) = (
            i64vec3(-16, 128, 0),
            i64vec3(-1, -128, 15),
            i64vec3(-1, 5, 10),
        );
        world.set_edit(top, Block::CRYSTAL);
        assert!(!world.is_loaded(col));
        world.load_column(col);
        assert_eq!(world.get(top), Block::CRYSTAL);
        assert_eq!(world.get(soil), Block::GRASS);
        world.set_edit(soil, Block::AIR);
        world.set_edit(bottom, Block::WOOD);
        world.unload_column(col);
        assert_eq!(world.column_keys(col).count(), 0);
        world.set_edit(top, Block::BRICK);
        world.load_column(col);
        assert_eq!(world.get(soil), Block::AIR);
        assert_eq!(world.get(top), Block::BRICK);
        assert_eq!(world.get(bottom), Block::WOOD);
    }

    #[test]
    fn bridge_can_be_placed_from_both_banks_and_crossed() {
        for seed in [0, 42, u32::MAX] {
            let mut world = World::seeded(seed);
            world.load_column(I64Vec2::ZERO);
            world.load_column(I64Vec2::NEG_Y);
            assert_eq!(world.safe_spawn(false), spawn(false));
            assert_eq!(world.safe_spawn(true), spawn(true));

            let near = Player::new(vec3(0.5, 6., 7.5));
            let far = Player::new(vec3(0.5, 6., 1.5));
            for z in [2, 6, 3, 5, 4] {
                let p = i64vec3(0, 5, z);
                assert!(!world.solid(p));
                assert!(!near.overlaps(p) && !far.overlaps(p));
                let eye = if z <= 4 { near.eye() } else { far.eye() };
                let face_z = if z <= 4 { z } else { z + 1 };
                let aim = vec3(0.5, 5.5, face_z as f32);
                let hit = raycast(&world, eye, aim - eye.relative_to(I64Vec3::ZERO), 7.).unwrap();
                assert_eq!(hit.block + hit.normal, p);
                world.set_edit(p, Block::WOOD);
            }
            world.unload_column(I64Vec2::ZERO);
            world.load_column(I64Vec2::ZERO);
            for (opposite, forward) in [(false, Vec3::NEG_Z), (true, Vec3::Z)] {
                let mut player = Player::new(spawn(opposite));
                for _ in 0..160 {
                    player.step(&world, forward, false, false, 1. / 60.);
                    assert!(player.grounded);
                }
                assert!(
                    player
                        .feet
                        .relative_to(I64Vec3::ZERO)
                        .distance(spawn(!opposite))
                        < 0.001
                );
            }
            world.set_edit(i64vec3(0, 6, 10), Block::BRICK);
            assert_ne!(world.safe_spawn(false), spawn(false));
        }
    }
}
