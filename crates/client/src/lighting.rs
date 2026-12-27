//! Lighting is derived from the client's resident blocks. Each mesh needs one
//! extra cell for smooth corner samples. At most 14 steps of attenuated light
//! plus that cell fit inside Stream's existing one-column terrain border.
use crate::pbr;
use glam::{I64Vec2, I64Vec3, IVec3, Vec3, Vec3Swizzles, i64vec2, i64vec3, vec3};
use std::collections::{HashMap, HashSet};
use voxel42_world::{Block, MIN_Y, SIDE, World, chunk_of};

const N: usize = SIDE as usize;
const EDGE: usize = N + 2;
const REACH: i64 = 15;

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Light(u16);

impl Light {
    pub const DARK: Self = Self(0);
    pub const SKY: Self = Self(15);
    fn emission(block: Block) -> Self {
        let [r, g, b] = pbr::get(block).emission.map(u16::from);
        Self(r << 4 | g << 8 | b << 12)
    }

    pub fn sky(self) -> u8 {
        (self.0 & 15) as u8
    }

    pub fn levels(self) -> [u8; 4] {
        [0, 4, 8, 12].map(|shift| ((self.0 >> shift) & 15) as u8)
    }

    pub fn rgb(self) -> Vec3 {
        let [_, r, g, b] = self.levels();
        vec3(r as f32, g as f32, b as f32) / 15.
    }

    pub fn color(self) -> Vec3 {
        shade(self.sky() as f32 / 15., self.rgb())
    }

    fn dim(self) -> Self {
        // Subtract only from nonzero channels, with no borrow between nibbles.
        let bits = self.0 | self.0 >> 2;
        Self(self.0 - ((bits | bits >> 1) & 0x1111))
    }

    fn merge(self, other: Self) -> Self {
        let mut result = 0;
        for mask in [0x000f, 0x00f0, 0x0f00, 0xf000] {
            result |= (self.0 & mask).max(other.0 & mask);
        }
        Self(result)
    }
}

/// Keep a faint cool silhouette in darkness. Artificial light reaches every
/// face, including undersides that receive very little directional sunlight.
pub fn shade(sky: f32, rgb: Vec3) -> Vec3 {
    let natural = vec3(0.06, 0.07, 0.10).lerp(Vec3::ONE, sky * sky);
    illuminate(natural, rgb)
}

/// Keep artificial light independent of the sun. The vertex shader blends
/// these endpoints so sunrise never requires a world-wide lighting rebuild.
pub fn night_shade(sky: f32, rgb: Vec3) -> Vec3 {
    let natural = vec3(0.06, 0.07, 0.10).lerp(vec3(0.24, 0.33, 0.49), sky * sky);
    illuminate(natural, rgb)
}

fn illuminate(natural: Vec3, rgb: Vec3) -> Vec3 {
    natural + rgb * (0.25 + 0.75 * rgb) * (Vec3::splat(1.13) - natural * 0.9)
}

pub fn affects_light(before: Block, after: Block) -> bool {
    before.is_solid() != after.is_solid()
        || before.is_foliage() != after.is_foliage()
        || Light::emission(before) != Light::emission(after)
}

#[derive(PartialEq, Eq)]
pub struct LightMap {
    pub crystal_lighting: bool,
    cells: Box<[Light]>,
}

impl LightMap {
    #[inline]
    pub fn get(&self, local: IVec3) -> Light {
        let p = local + IVec3::ONE;
        self.cells[p.x as usize + EDGE * (p.z as usize + EDGE * p.y as usize)]
    }

    #[cfg(test)]
    pub fn build(world: &World, key: I64Vec3) -> Self {
        let mut solver = Solver::default();
        solver.single(world, key)
    }

    pub fn uniform(light: Light) -> Self {
        Self {
            crystal_lighting: true,
            cells: vec![light; EDGE.pow(3)].into_boxed_slice(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct LightingOptions {
    pub leaf_transmission: bool,
    pub uniform_sky: bool,
    pub disable_crystals: bool,
}

/// Reuse one scratch volume for all chunks. The skyline accounts for every
/// occupied height, including roofs thousands of empty blocks above a cave.
#[derive(Default)]
struct Solver {
    options: LightingOptions,
    // Highest leaf and highest opaque surface in each vertical shaft.
    canopy: Vec<i32>,
    roof: Vec<i32>,
    solid: Vec<bool>,
    field: Vec<Light>,
    queue: Vec<usize>,
}

impl Solver {
    fn uniform_map(&self) -> Option<LightMap> {
        (self.options.uniform_sky && self.options.disable_crystals).then(|| LightMap {
            crystal_lighting: false,
            ..LightMap::uniform(Light::SKY)
        })
    }

    // Neighboring chunks share most of their flood volume. Group work in
    // bounded tiles, breaking at vertical gaps so neither a distant roof nor
    // a shaft through thousands of chunks creates a world-height array.
    fn batch(&mut self, world: &World, keys: &[I64Vec3], mut emit: impl FnMut(I64Vec3, LightMap)) {
        if self.options.uniform_sky && self.options.disable_crystals {
            for &key in keys {
                emit(key, self.uniform_map().unwrap());
            }
            return;
        }
        let Some(start) = keys.iter().map(|k| k.xz()).reduce(I64Vec2::min) else {
            return;
        };
        let mut tiles = HashMap::<_, Vec<_>>::new();
        for &key in keys {
            tiles.entry((key.xz() - start) / 3).or_default().push(key);
        }
        for keys in tiles.values_mut() {
            let min = keys.iter().map(|k| k.xz()).reduce(I64Vec2::min).unwrap() - 1;
            let max = keys.iter().map(|k| k.xz()).reduce(I64Vec2::max).unwrap() + 1;
            let size = max - min + 1;
            self.prepare(world, min, size);
            keys.sort_unstable_by_key(|k| k.y);
            let mut rest = keys.as_slice();
            while !rest.is_empty() {
                let mut n = 1;
                while n < rest.len() && rest[n].y <= rest[n - 1].y + 1 && rest[n].y < rest[0].y + 6
                {
                    n += 1;
                }
                let origin = i64vec3(min.x, rest[0].y - 1, min.y);
                let dims = i64vec3(size.x, rest[n - 1].y - rest[0].y + 3, size.y);
                self.solve(world, origin, dims);
                for &key in &rest[..n] {
                    emit(key, self.extract(key - origin, dims));
                }
                rest = &rest[n..];
            }
        }
    }

    fn single(&mut self, world: &World, key: I64Vec3) -> LightMap {
        if let Some(map) = self.uniform_map() {
            return map;
        }
        let origin = key - I64Vec3::ONE;
        let dims = I64Vec3::splat(3);
        self.prepare(world, origin.xz(), dims.xz());
        self.solve(world, origin, dims);
        self.extract(I64Vec3::ONE, dims)
    }

    fn prepare(&mut self, world: &World, origin: I64Vec2, size: I64Vec2) {
        let width = size.x as usize * N;
        let layer = width * size.y as usize * N;
        if self.options.uniform_sky {
            return;
        }
        self.canopy.clear();
        if self.options.leaf_transmission {
            self.canopy.resize(layer, (MIN_Y - 1) as i32);
        }
        self.roof.clear();
        self.roof.resize(layer, (MIN_Y - 1) as i32);
        for dz in 0..size.y as usize {
            for dx in 0..size.x as usize {
                let col = origin + i64vec2(dx as i64, dz as i64);
                let mut keys: Vec<_> = world.column_keys(col).collect();
                keys.sort_unstable_by_key(|key| -key.y);
                let base = N * (dx + width * dz);
                let mut remaining = N * N;
                for key in keys {
                    let Some(blocks) = world.chunk_blocks(key) else {
                        continue;
                    };
                    for z in 0..N {
                        for x in 0..N {
                            let roof = &mut self.roof[base + x + width * z];
                            if *roof < MIN_Y as i32 {
                                let i = x + N * z;
                                for y in (0..N).rev() {
                                    let block = blocks[i + y * N * N];
                                    if !block.is_solid() {
                                        continue;
                                    }
                                    let height = (key.y * SIDE) as i32 + y as i32;
                                    if self.options.leaf_transmission && block.is_foliage() {
                                        let canopy = &mut self.canopy[base + x + width * z];
                                        *canopy = (*canopy).max(height);
                                        continue;
                                    }
                                    *roof = height;
                                    remaining -= 1;
                                    break;
                                }
                            }
                        }
                    }
                    if remaining == 0 {
                        break;
                    }
                }
            }
        }
    }

    fn solve(&mut self, world: &World, origin: I64Vec3, size: I64Vec3) {
        let [nx, ny, nz] = size.to_array().map(|n| n as usize);
        let width = nx * N;
        let layer = width * nz * N;
        let height = ny * N;
        self.solid.clear();
        self.solid.resize(layer * height, true);
        self.field.clear();
        self.field.resize(layer * height, Light::DARK);
        self.queue.clear();

        // Leave an opaque guard cell around the six sides. Even the nearest
        // guard cell is 15 steps from a sample and contributes zero light.
        let bottom = (origin.y * SIDE) as i32;
        for dy in 0..ny {
            for dz in 0..nz {
                for dx in 0..nx {
                    let neighbor = origin + i64vec3(dx as i64, dy as i64, dz as i64);
                    let blocks = world.chunk_blocks(neighbor);
                    for y in 0..N {
                        let h = dy * N + y;
                        if h == 0 || h == height - 1 || bottom + (h as i32) < MIN_Y as i32 {
                            continue;
                        }
                        for z in 0..N {
                            let row = dz * N + z;
                            if row == 0 || row == nz * N - 1 {
                                continue;
                            }
                            let base = dx * N + row * width;
                            let start = (z + y * N) * N;
                            for x in usize::from(dx == 0)..N - usize::from(dx == nx - 1) {
                                let i = base + x + h * layer;
                                let block = blocks.map_or(Block::AIR, |b| b[start + x]);
                                if !block.is_solid() {
                                    self.solid[i] = false;
                                    let height = bottom + h as i32;
                                    if self.options.uniform_sky {
                                        self.field[i] = Light::SKY;
                                    } else if height > self.roof[base + x] {
                                        // Filter once per canopy. Level 14 brightens the ground
                                        // without treating the shaft as exposed to direct sun.
                                        self.field[i] = if self.options.leaf_transmission
                                            && height < self.canopy[base + x]
                                        {
                                            Light::SKY.dim()
                                        } else {
                                            Light::SKY
                                        };
                                    }
                                } else if !self.options.disable_crystals {
                                    let source = Light::emission(block);
                                    if source != Light::DARK {
                                        self.field[i] = source;
                                        self.queue.push(i);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Only the edges of direct sky seed the flood. Clear air straight
        // down a shaft is already at full intensity, regardless of depth.
        for i in layer..layer * (height - 1) {
            if !self.solid[i] && self.field[i] == Light::DARK {
                // Filtered shafts also light adjacent cave mouths.
                let sky = [i - 1, i + 1, i - width, i + width]
                    .into_iter()
                    .map(|j| self.field[j].sky())
                    .max()
                    .unwrap();
                if sky == 15 || (self.options.leaf_transmission && sky == 14) {
                    self.field[i] = Light(u16::from(sky - 1));
                    self.queue.push(i);
                }
            }
        }
        let mut cursor = 0;
        while cursor < self.queue.len() {
            let i = self.queue[cursor];
            cursor += 1;
            let next = self.field[i].dim();
            if next == Light::DARK {
                continue;
            }
            for j in [i - 1, i + 1, i - width, i + width, i - layer, i + layer] {
                if self.solid[j] {
                    continue;
                }
                let combined = self.field[j].merge(next);
                if combined != self.field[j] {
                    self.field[j] = combined;
                    self.queue.push(j);
                }
            }
        }
    }

    fn extract(&self, offset: I64Vec3, size: I64Vec3) -> LightMap {
        let width = size.x as usize * N;
        let layer = width * size.z as usize * N;
        let [left, bottom, back] = offset.to_array().map(|n| n as usize * N - 1);
        let mut cells = Vec::with_capacity(EDGE.pow(3));
        for y in bottom..bottom + EDGE {
            for z in back..back + EDGE {
                let start = y * layer + z * width + left;
                cells.extend_from_slice(&self.field[start..start + EDGE]);
            }
        }
        LightMap {
            crystal_lighting: !self.options.disable_crystals,
            cells: cells.into_boxed_slice(),
        }
    }
}

// Only an unobstructed shaft can transmit a change in direct sunlight all
// the way down. Stop at the first unchanged blocker below the edit span.
fn sunlight_floor(
    world: &World,
    xz: I64Vec2,
    bottom: i64,
    top: i64,
    leaf_transmission: bool,
) -> i64 {
    let column = xz.div_euclid(I64Vec2::splat(SIDE));
    let local = xz - column * SIDE;
    let i = (local.x + SIDE * local.y) as usize;
    let mut floor = MIN_Y;
    for key in world.column_keys(column) {
        let base = key.y * SIDE;
        if base + SIDE <= floor || (base >= bottom && base + SIDE <= top + 1) {
            continue;
        }
        let Some(blocks) = world.chunk_blocks(key) else {
            continue;
        };
        for y in (0..N).rev() {
            let h = base + y as i64;
            let block = blocks[i + y * N * N];
            if (h < bottom || h > top)
                && block.is_solid()
                && !(leaf_transmission && block.is_foliage())
            {
                if h > top {
                    return bottom;
                }
                floor = floor.max(h + 1);
                break;
            }
        }
    }
    floor
}

/// Only rendered columns retain light. Border columns contribute blocks to
/// the solver but need no light allocations of their own.
#[derive(Default)]
pub struct Lighting {
    maps: HashMap<I64Vec2, HashMap<i64, LightMap>>,
    solver: Solver,
}

impl Lighting {
    pub fn set_options(&mut self, options: LightingOptions) -> bool {
        if self.solver.options == options {
            return false;
        }
        self.solver.options = options;
        self.maps.clear();
        true
    }

    pub fn cached(&self, key: I64Vec3) -> Option<&LightMap> {
        self.maps.get(&key.xz())?.get(&key.y)
    }

    pub fn load(&mut self, world: &World, column: I64Vec2) {
        self.load_columns(world, &[column]);
    }

    pub fn load_columns(&mut self, world: &World, columns: &[I64Vec2]) {
        let mut keys = Vec::new();
        for &column in columns {
            self.maps.entry(column).or_default().clear();
            keys.extend(world.column_keys(column));
        }
        self.solver.batch(world, &keys, |key, lights| {
            self.maps.get_mut(&key.xz()).unwrap().insert(key.y, lights);
        });
    }

    pub fn remove(&mut self, column: I64Vec2) {
        self.maps.remove(&column);
    }

    // New construction and observers in an otherwise empty chunk (such as
    // the space below a high bridge) may need a field after initial meshing.
    pub fn map(&mut self, world: &World, key: I64Vec3) -> &LightMap {
        let column = key.xz();
        self.maps
            .entry(column)
            .or_default()
            .entry(key.y)
            .or_insert_with(|| self.solver.single(world, key))
    }

    pub fn sample(&mut self, world: &World, p: I64Vec3) -> Light {
        let key = chunk_of(p);
        if !self.maps.contains_key(&key.xz()) {
            return Light::SKY;
        }
        self.map(world, key).get((p - key * SIDE).as_ivec3())
    }

    /// Recompute from the final batch so removing a source never leaves a
    /// residual glow. Only re-upload a neighbor if its sampled field changed.
    pub fn relight(&mut self, world: &World, changes: &[I64Vec3], dirty: &mut HashSet<I64Vec3>) {
        if changes.is_empty() {
            return;
        }
        // Group tall edits (e.g. a shaft) before querying the new roof.
        let mut spans = HashMap::new();
        for p in changes {
            let (lo, hi) = spans.entry(p.xz()).or_insert((p.y, p.y));
            *lo = (*lo).min(p.y);
            *hi = (*hi).max(p.y);
        }
        let mut regions = HashMap::new();
        for (xz, (bottom, top)) in spans {
            let low = (sunlight_floor(
                world,
                xz,
                bottom,
                top,
                self.solver.options.leaf_transmission,
            ) - REACH)
                .div_euclid(SIDE);
            let high = (top + REACH).div_euclid(SIDE);
            let start = (xz - REACH).div_euclid(I64Vec2::splat(SIDE));
            let end = (xz + REACH).div_euclid(I64Vec2::splat(SIDE));
            for x in start.x..=end.x {
                for z in start.y..=end.y {
                    let (lo, hi) = regions.entry(i64vec2(x, z)).or_insert((low, high));
                    *lo = (*lo).min(low);
                    *hi = (*hi).max(high);
                }
            }
        }
        let mut keys = Vec::new();
        for (column, (lo, hi)) in regions {
            let Some(maps) = self.maps.get(&column) else {
                continue;
            };
            keys.extend(
                maps.keys()
                    .filter(|y| (lo..=hi).contains(*y))
                    .map(|&y| i64vec3(column.x, y, column.y)),
            );
        }
        // A snapshot can introduce whole new vertical chunks at once.
        keys.extend(dirty.iter().copied().filter(|key| {
            self.maps
                .get(&key.xz())
                .is_some_and(|maps| !maps.contains_key(&key.y))
                && world.chunk_blocks(*key).is_some()
        }));
        self.solver.batch(world, &keys, |key, updated| {
            let maps = self.maps.get_mut(&key.xz()).unwrap();
            if maps.get(&key.y) != Some(&updated) {
                maps.insert(key.y, updated);
                dirty.insert(key);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::{MAX_Y, Shape};

    #[test]
    fn four_channels_dim_and_merge_independently() {
        assert_eq!(size_of::<Light>(), 2);
        for value in 0..=u16::MAX {
            let light = Light(value);
            let other = Light(!value);
            let [sky, ..] = light.levels();
            assert_eq!(light.sky(), sky);
            assert_eq!(
                light.dim().levels(),
                light.levels().map(|n| n.saturating_sub(1))
            );
            assert_eq!(
                light.merge(other).levels(),
                light.levels().map(|n| n.max(15 - n))
            );
        }
        let lit = Light::emission(Block::CRYSTAL).color();
        assert!(lit.y > lit.z && lit.z > lit.x);
        assert!(Light::DARK.color().max_element() <= 0.1);
        assert!(Light::SKY.color().abs_diff_eq(Vec3::ONE, 1e-6));
    }

    #[test]
    fn only_occlusion_and_emission_require_a_flood() {
        let clump = Block::new(Block::LONG_GRASS.id(), 3, 0).unwrap();
        let crystal = Block::CRYSTAL.with_shape(Shape::HighRamp).unwrap();
        assert!(!affects_light(Block::AIR, clump));
        assert!(!affects_light(Block::WOOD, Block::STONE));
        assert!(affects_light(clump, Block::STONE));
        assert!(affects_light(Block::STONE, crystal));
        assert!(!affects_light(crystal, Block::CRYSTAL));
    }

    #[test]
    fn skylight_and_crystal_light_can_be_disabled_independently() {
        let mut world = World::default();
        for x in -5..=5 {
            for z in -5..=5 {
                world.set(i64vec3(x, 6, z), Block::LEAVES);
            }
        }
        world.set(I64Vec3::X, Block::CRYSTAL);
        let mut lights = Lighting::default();
        for uniform_sky in [true, false] {
            for disable_crystals in [false, true] {
                lights.set_options(LightingOptions {
                    uniform_sky,
                    disable_crystals,
                    ..Default::default()
                });
                lights.load(&world, I64Vec2::ZERO);
                let sample = lights.sample(&world, I64Vec3::ZERO);
                assert_eq!(sample.sky() == 15, uniform_sky);
                assert_eq!(sample.rgb() == Vec3::ZERO, disable_crystals);
                assert_eq!(
                    lights.solver.single(&world, I64Vec3::ZERO).get(IVec3::ZERO),
                    sample
                );
            }
        }
    }

    #[test]
    fn canopy_filters_sky_but_solid_roofs_still_block_it() {
        let mut world = World::default();
        for x in -5..=5 {
            for z in -5..=5 {
                world.set(i64vec3(x, 32, z), Block::LEAVES);
            }
        }
        let p = I64Vec3::ZERO;
        let roof = i64vec3(0, 48, 0);
        world.set(p, Block::AIR);
        let mut lights = Lighting::default();
        lights.load(&world, p.xz());
        let shaded = lights.sample(&world, p);
        assert!(shaded.sky() < 14);
        let filtered = LightingOptions {
            leaf_transmission: true,
            ..Default::default()
        };
        assert!(lights.set_options(filtered));
        lights.load(&world, p.xz());
        assert_eq!(lights.sample(&world, p).sky(), 14);
        assert!(!lights.set_options(filtered));
        assert!(affects_light(Block::STONE, Block::AMBER));
        for (block, expected) in [(Block::STONE, 13), (Block::AMBER, 14)] {
            world.set(roof, block);
            lights.relight(&world, &[roof], &mut HashSet::new());
            assert_eq!(lights.sample(&world, p).sky(), expected);
        }
        assert!(lights.set_options(LightingOptions::default()));
        lights.load(&world, p.xz());
        assert_eq!(lights.sample(&world, p), shaded);
    }

    #[test]
    fn a_distant_roof_and_a_single_skylight_reach_the_bottom_of_the_world() {
        let mut world = World::default();
        for x in -16..=31 {
            for z in -16..=16 {
                world.set(i64vec3(x, MAX_Y, z), Block::STONE);
            }
        }
        let hatch = i64vec3(0, MAX_Y, 0);
        let floor = i64vec3(0, MIN_Y, 0);
        world.set(floor, Block::AIR);
        let mut lights = Lighting::default();
        lights.load(&world, I64Vec2::ZERO);
        assert_eq!(lights.sample(&world, floor), Light::DARK);
        let mut dirty = HashSet::new();
        world.set(hatch, Block::AIR);
        lights.relight(&world, &[hatch], &mut dirty);
        assert!(dirty.contains(&chunk_of(floor)));
        assert_eq!(lights.sample(&world, floor), Light::SKY);
        for distance in 1..=15 {
            let p = floor + I64Vec3::X * distance;
            assert_eq!(lights.sample(&world, p).sky(), 15 - distance as u8);
        }
        world.set(hatch, Block::WOOD);
        lights.relight(&world, &[hatch], &mut dirty);
        assert_eq!(lights.sample(&world, floor), Light::DARK);
        // An intervening ceiling cuts off direct rays even after removing the roof.
        world.set(i64vec3(0, 100, 0), Block::STONE);
        assert_eq!(
            sunlight_floor(&world, I64Vec2::ZERO, MAX_Y, MAX_Y, false),
            101
        );
        assert_eq!(sunlight_floor(&world, I64Vec2::ZERO, 12, 12, false), 12);
    }

    #[test]
    fn crystals_spread_around_corners_and_recover_after_removal_and_eviction() {
        let mut world = World::seeded(42);
        let seam = i64vec3(1 << 60, -30_001, -(1 << 60) + 2);
        let west = chunk_of(seam - I64Vec3::X).xz();
        let east = chunk_of(seam).xz();
        // An L-shaped tunnel in implicit rock, crossing a vertical and
        // horizontal chunk seam. The distant end has no direct sight line.
        for x in -4..=12 {
            world.set_edit(seam + I64Vec3::X * x, Block::AIR);
        }
        for y in 1..=3 {
            world.set_edit(seam + I64Vec3::Y * y, Block::AIR);
        }
        let source = seam - I64Vec3::X * 4;
        let second = seam + I64Vec3::X * 6;
        let bend = seam + I64Vec3::Y * 3;
        world.set_edit(source, Block::CRYSTAL);
        for x in -2..=1 {
            for z in -1..=1 {
                world.load_column(east + i64vec2(x, z));
            }
        }
        let mut lights = Lighting::default();
        lights.load(&world, east);
        lights.load(&world, west);
        assert_eq!(
            lights.sample(&world, seam),
            Light::emission(Block::CRYSTAL).dim().dim().dim().dim()
        );
        assert_eq!(lights.sample(&world, bend).levels(), [0, 1, 8, 6]);
        assert_eq!(lights.sample(&world, seam - I64Vec3::Z), Light::DARK);
        assert_eq!(
            lights.sample(&world, source + I64Vec3::X * 14).levels(),
            [0, 0, 1, 0]
        );
        assert_eq!(lights.sample(&world, source + I64Vec3::X * 15), Light::DARK);
        world.set_edit(second, Block::CRYSTAL);
        let mut dirty = HashSet::new();
        lights.relight(&world, &[second], &mut dirty);
        assert_eq!(lights.sample(&world, bend).levels(), [0, 1, 8, 6]);
        world.set_edit(source, Block::AIR);
        dirty.clear();
        lights.relight(&world, &[source], &mut dirty);
        assert!(dirty.contains(&chunk_of(seam)));
        assert_eq!(lights.sample(&world, bend).levels(), [0, 0, 6, 4]);
        lights.remove(east);
        world.unload_column(east);
        assert!(!lights.maps.contains_key(&east));
        world.load_column(east);
        lights.load(&world, east);
        assert_eq!(lights.sample(&world, bend).levels(), [0, 0, 6, 4]);
        world.set_edit(second, Block::STONE);
        lights.relight(&world, &[second], &mut dirty);
        assert_eq!(lights.sample(&world, bend), Light::DARK);
    }

    #[test]
    fn spawn_tile_matches_individual_columns_after_edits() {
        let mut world = World::seeded(42);
        for z in -2..=2 {
            for x in -2..=2 {
                world.load_column(i64vec2(x, z));
            }
        }
        let columns: Vec<_> = (-1..=1)
            .flat_map(|z| (-1..=1).map(move |x| i64vec2(x, z)))
            .collect();
        let mut tile = Lighting::default();
        tile.load_columns(&world, &columns);
        world.set_edit(i64vec3(-1, 15, 0), Block::CRYSTAL);
        world.set_edit(i64vec3(16, 200, 16), Block::STONE);
        tile.load_columns(&world, &columns);
        let mut separate = Lighting::default();
        for &column in &columns {
            separate.load(&world, column);
        }
        assert!(tile.maps == separate.maps);
    }

    #[test]
    fn a_batch_matches_independent_solves_including_halos_and_sparse_heights() {
        let mut world = World::default();
        let mut lights = Lighting::default();
        let mut dirty = HashSet::new();
        let mut edits = Vec::new();
        for p in [
            i64vec3(-2, 15, 8),
            i64vec3(6, 16, 5),
            i64vec3(15, -1, 7),
            i64vec3(21, 64, 18),
            i64vec3(21, 65, 16),
            i64vec3(22, 31999, 17),
        ] {
            let key = chunk_of(p);
            lights.load(&world, key.xz());
            dirty.insert(key);
            edits.push(p);
        }
        for &p in &edits {
            world.set(p, Block::CRYSTAL);
            world.set(p + I64Vec3::X, Block::STONE);
        }
        lights.relight(&world, &edits, &mut dirty);
        for key in dirty {
            let map = &lights.maps[&key.xz()][&key.y];
            assert!(map == &LightMap::build(&world, key), "mismatch at {key}");
        }
        assert!(lights.solver.field.len() <= (5 * N) * (5 * N) * (8 * N));
    }
}
