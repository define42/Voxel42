//! Version 5 of the seeded landscape. Generation only reads world coordinates
//! and the seed, never the load order or contents of neighboring columns.
pub(super) mod crown;

use super::{Block, FLOOR, SIDE, Shape, World, noise};
use glam::{I64Vec2, I64Vec3, Vec3, i64vec2, i64vec3, vec3};

// Highest cell of the river and of inland lakes. The visible surface sits
// an eighth of a block below the adjoining beach.
const WATER_LEVEL: i64 = 3;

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
        // A 17×17 lattice supplies the corners of all 16×16 surface cells.
        // Adjacent columns sample the exact same integer points on their seam.
        const WIDTH: usize = SIDE as usize + 1;
        let lattice: [[i64; WIDTH]; WIDTH] = std::array::from_fn(|z| {
            std::array::from_fn(|x| terrain.height(origin + i64vec2(x as i64, z as i64)))
        });
        let surface: [(i64, i64, Block); (SIDE * SIDE) as usize] = std::array::from_fn(|i| {
            let (x, z) = (i % SIDE as usize, i / SIDE as usize);
            let p = origin + i64vec2(x as i64, z as i64);
            let (height, top) = beach(p).unwrap_or_else(|| {
                surface_piece([
                    lattice[z][x],
                    lattice[z][x + 1],
                    lattice[z + 1][x + 1],
                    lattice[z + 1][x],
                ])
            });
            let soil = 1 + (terrain.hash(p, 41) % 2) as i64;
            (height, soil, top)
        });
        let max_y = surface.iter().map(|s| s.0).max().unwrap().max(WATER_LEVEL);
        for cy in FLOOR.div_euclid(SIDE)..=max_y.div_euclid(SIDE) {
            let chunk = self.chunk_mut(i64vec3(column.x, cy, column.y));
            for (layer, row) in chunk.chunks_exact_mut(surface.len()).enumerate() {
                let y = cy * SIDE + layer as i64;
                for (voxel, &(height, soil, top)) in row.iter_mut().zip(&surface) {
                    *voxel = match height - y {
                        ..0 if y <= WATER_LEVEL => Block::WATER,
                        ..0 => Block::AIR,
                        0 => top,
                        depth if depth <= soil => Block::SOIL,
                        _ if y == 0 || y == -2 => Block::SAND,
                        _ => Block::STONE,
                    };
                }
            }
        }
        terrain.decorate(origin, |p, block, root| {
            if (origin.x..origin.x + SIDE).contains(&p.x)
                && (origin.y..origin.y + SIDE).contains(&p.z)
            {
                // Embed the foot of a trunk or outcrop in the hillside.
                // Leaves and hanging moss never replace the ground.
                let old = self.get(p);
                if old.is_air()
                    || (old.shape() != Shape::Cube && matches!(block, Block::WOOD | Block::STONE))
                {
                    self.set(p, block);
                    if block == Block::WOOD {
                        self.branch(p, root);
                    }
                }
            }
        });
        for (i, &(height, _, top)) in surface.iter().enumerate() {
            if top == Block::GRASS {
                self.wild_plant(i64vec3(
                    origin.x + i as i64 % SIDE,
                    height,
                    origin.y + i as i64 / SIDE,
                ));
            }
        }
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

/// Heights name the highest filled cell at each lattice point. One-block
/// rises fit in one surface piece. Keep the original column height at cliffs
/// and ambiguous saddles where no single ramp or corner can join all edges.
fn surface_piece(corners: [i64; 4]) -> (i64, Block) {
    let material = |y| {
        if y <= WATER_LEVEL {
            Block::SAND
        } else {
            Block::GRASS
        }
    };
    let high = *corners.iter().max().unwrap();
    if corners.iter().all(|&y| high - y <= 1) {
        let heights = corners.map(|y| u8::from(y == high));
        if let Some(top) = Block::from_heights(material(high), heights) {
            return (high, top);
        }
    }
    (corners[0], material(corners[0]))
}

struct Terrain(u32);

impl Terrain {
    fn hash(&self, p: I64Vec2, channel: i64) -> u32 {
        noise(i64vec3(p.x, channel ^ i64::from(self.0), p.y))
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
        // Spread the uplands over wider ridges so most rises fit a 45° slope.
        let highland = (self.sample(p, 48) + 35).max(0);
        let hills = 6
            + (self.sample(p, 64) * 7
                + self.sample(p, 16) * 4
                + self.sample(p, 8)
                + self.sample(p, 4) / 2
                + highland * highland / 15)
                / 256;

        // Ease the two riverbanks into the surrounding landscape. The ravine
        // extends beyond the crossing, meandering and narrowing at the ends.
        let blend = ((x - 6).max(z - 9) * 16).clamp(0, 256);
        let peaks = (11 - (x - 15).abs() - (z - 42).abs() / 2).max(0);
        let valley = 7 + x / 2 + z / 7 + (z - 52).max(0);
        let mut h = mix(5, (hills + peaks).min(valley), blend);
        // Two low, offset shoulders on the far bank leave the path from the
        // bridge open. Each tier rises at most one unit per lattice cell.
        if x < 16 && (-22..0).contains(&p.y) {
            let east = (p.x - 6).abs().max((p.y + 10).abs() - 2);
            let west = ((p.x + 5).abs() - 1).max((p.y + 12).abs());
            h = h.max((9 - east).min(8)).max((8 - west).min(7));
        }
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

    fn decorate(&self, origin: I64Vec2, mut put: impl FnMut(I64Vec3, Block, I64Vec3)) {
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
                        I64Vec3::ZERO,
                    );
                }
            }
        }
        let mut feature = |p: I64Vec2, h, color| {
            if p.cmplt(origin - 5).any() || p.cmpge(origin + SIDE + 5).any() {
                return;
            }
            let root = i64vec3(p.x, self.height(p) + 1, p.y);
            let mut put = |cell, block| put(cell, block, root);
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
                if meadow || clearing || self.height(p) <= WATER_LEVEL {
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

// Two short sandy ramps leave the bridge lane clear and give swimmers
// a way out of the steep spawn ravine on either side of the crossing.
fn beach(p: I64Vec2) -> Option<(i64, Block)> {
    let (rise, facing) = match (p.x, p.y) {
        (-3..=-2, 1..=2) => (2 - p.y, 0),
        (2..=3, 6..=7) => (p.y - 6, 8),
        _ => return None,
    };
    let slope = Block::SAND.with_shape(Shape::Ramp).unwrap();
    Some((
        WATER_LEVEL + 1 + rise,
        Block::new(slope.id(), 0, facing).unwrap(),
    ))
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
    // At a high corner the slope occupies root.y - 1. Full ground blocks
    // are left intact by the decoration writer.
    for y in -1..=height {
        put(root + I64Vec3::Y * y, Block::WOOD);
    }
    let top = root + I64Vec3::Y * height;
    for (x, z) in [(-1, 0), (1, 1), (0, -1)] {
        put(top + i64vec3(x, -1, z), Block::WOOD);
        put(top + i64vec3(2 * x, 0, 2 * z), Block::WOOD);
    }
    crown::foliage(top, color, false, put);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Player, raycast};
    use crate::{HORIZONTAL_LIMIT, MAX_Y, MIN_Y, chunk_of, in_bounds};
    use glam::Vec3Swizzles;

    #[test]
    fn seeded_landscape_v5_is_reproducible() {
        // Include vegetation so the client and server agree on every cell.
        for (seed, column, expected) in [
            (42, i64vec2(0, 0), 0x1230_3c42_6bc3_4d0e),
            (u32::MAX, i64vec2(-62_500, 62_499), 0x2855_16af_55b3_273d),
            (74_890, i64vec2(2718, -3141), 0x70dd_b3f9_6ad0_9a08),
            (42, i64vec2(1 << 52, -(1 << 55)), 0xbb62_f7c8_f367_c7ae),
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
    fn canopy_ramps_meet_and_edits_survive_seam_reloads() {
        let mut world = World::seeded(42);
        let top = i64vec3(-10, Terrain(42).height(i64vec2(-10, 0)) + 7, 0);
        let north = i64vec2(-1, -1);
        let south = i64vec2(-1, 0);
        world.load_column(south);
        world.load_column(north);
        // North edge of the top lobe, and underside of the western lobe.
        let tip = top + i64vec3(0, 3, -3);
        let outside = top + i64vec3(-4, -1, 0);
        for (start, step, inverted) in [(tip, I64Vec3::Z, false), (outside, I64Vec3::X, true)] {
            let low = world.get(start);
            let high = world.get(start + step);
            assert_eq!(low.shape(), Shape::LowRamp);
            assert_eq!(high.shape(), Shape::HighRamp);
            assert_eq!(low.inverted(), inverted);
            assert_eq!(high.inverted(), inverted);
            let [x, _, z] = step.as_vec3().to_array();
            assert_eq!(low.thickness(x, z), 0.5);
            assert_eq!(high.thickness(0., 0.), 0.5);
            assert_eq!(high.thickness(x, z), 1.);
        }
        let edge = top + i64vec3(1, 3, 0);
        let here = world.get(edge);
        let there = world.get(edge - I64Vec3::Z);
        assert!(here.shape().is_shallow() && there.shape().is_shallow());
        for x in [0., 0.5, 1.] {
            assert_eq!(here.surface_height(x, 0.), there.surface_height(x, 1.));
        }
        world.set_edit(edge, Block::AIR);
        world.unload_column(south);
        world.unload_column(north);
        world.load_column(north);
        world.load_column(south);
        assert_eq!(world.get(edge), Block::AIR);
        assert_eq!(world.get(edge - I64Vec3::Z), there);
    }

    #[test]
    fn ramps_and_corners_share_edge_endpoints_across_columns() {
        let mut world = World::seeded(42);
        for x in [-1, 0] {
            for z in [-2, -1] {
                world.load_column(i64vec2(x, z));
            }
        }
        let surface = |p: I64Vec2| {
            let y = world.surface_y(p.x, p.y).unwrap();
            let b = world.get(i64vec3(p.x, y, p.y));
            (b.shape(), b.heights().map(|h| y + i64::from(h)))
        };
        let mut shapes = Vec::new();
        for (axis, near, far) in [(I64Vec2::X, [1, 2], [0, 3]), (I64Vec2::Y, [3, 2], [0, 1])] {
            let mut pairs = 0;
            for i in -SIDE..SIDE {
                let p = i64vec2(0, -SIDE) + (I64Vec2::ONE - axis) * i;
                let (a, left) = surface(p - axis);
                let (b, right) = surface(p);
                // A shallow leaf can be the highest block above a hillside.
                if a != Shape::Cube && b != Shape::Cube && !a.is_shallow() && !b.is_shallow() {
                    assert_eq!(near.map(|i| left[i]), far.map(|i| right[i]));
                    shapes.extend([a, b]);
                    pairs += 1;
                }
            }
            assert!(pairs > 0);
        }
        for shape in [Shape::Ramp, Shape::Inner, Shape::Outer] {
            assert!(shapes.contains(&shape));
        }
    }

    #[test]
    fn far_bank_hill_can_be_walked_both_ways_and_edited() {
        let mut world = World::seeded(42);
        let column = I64Vec2::NEG_Y;
        world.load_column(column);
        let mut player = Player::new(vec3(5.5, 6., -0.5));
        for (direction, goal) in [
            (Vec3::NEG_Z, vec3(5.5, 9., -7.7)),
            (Vec3::Z, vec3(5.5, 6., -0.5)),
        ] {
            for _ in 0..96 {
                player.step(&world, direction, false, false, 1. / 60.);
                assert!(player.grounded);
            }
            assert!(player.feet.relative_to(I64Vec3::ZERO).distance(goal) < 0.001);
        }
        let p = i64vec3(5, 6, -5);
        let q = p + I64Vec3::X;
        let ramp = world.get(p);
        assert_eq!(ramp.shape(), Shape::Ramp);
        world.set_edit(p, Block::AIR);
        world.set_edit(q, Block::BRICK);
        world.unload_column(column);
        world.load_column(column);
        assert_eq!(world.get(p), Block::AIR);
        assert_eq!(world.get(q), Block::BRICK);
        assert_eq!(world.get(p - I64Vec3::X), ramp);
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
