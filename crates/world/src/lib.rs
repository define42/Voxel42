//! Browser-independent voxel storage, generation, and player simulation.
mod block;
pub mod combat;
mod islands;
mod material;
pub mod player;
mod terrain;
mod vegetation;
mod water;
pub mod weather;

use glam::{I64Vec2, I64Vec3, Vec3Swizzles};
use std::collections::{HashMap, HashSet};
pub use terrain::{Biome, Climate, WATER_LEVEL, climate, distant_tree, spawn, terrain_point};

pub use block::{Block, Shape};
pub use material::Mapping;

pub const SIDE: i64 = 16;
pub const MIN_Y: i64 = -32_768;
pub const MAX_Y: i64 = 32_767;
/// Leave space for the streaming halo and generation beyond the last player cell.
pub const HORIZONTAL_LIMIT: i64 = i64::MAX - 1024;
const FLOOR: i64 = -SIDE;
const VOLUME: usize = (SIDE * SIDE * SIDE) as usize;
type Chunk = [Block; VOLUME];
static STONE: Chunk = [Block::STONE; VOLUME];

pub fn in_bounds(p: I64Vec3) -> bool {
    let horizontal = -HORIZONTAL_LIMIT..=HORIZONTAL_LIMIT;
    horizontal.contains(&p.x) && horizontal.contains(&p.z) && (MIN_Y..=MAX_Y).contains(&p.y)
}

fn deep(key: I64Vec3) -> bool {
    (MIN_Y / SIDE..FLOOR / SIDE).contains(&key.y)
}

#[derive(Default)]
pub struct World {
    chunks: HashMap<I64Vec3, Box<Chunk>>,
    // Index occupied heights so eviction and remeshing only touch this column.
    columns: HashMap<I64Vec2, Vec<I64Vec3>>,
    seed: Option<u32>,
    edits: HashMap<I64Vec2, HashMap<I64Vec3, Block>>,
    growth: vegetation::Growth,
    // Player offsets survive eviction. Generated wood, including zero-offset
    // trunks, belongs to its resident column and uses the bark finish.
    grains: HashMap<I64Vec3, u32>,
    branches: HashMap<I64Vec2, HashMap<I64Vec3, u32>>,
    // Implicit stone chunks across seams from holes need meshes too. Like
    // edits, this small index survives eviction and supports either load order.
    exposed: HashMap<I64Vec2, HashSet<I64Vec3>>,
}

// Euclidean division keeps cells just west of zero in chunk -1.
pub fn chunk_of(p: I64Vec3) -> I64Vec3 {
    p.div_euclid(I64Vec3::splat(SIDE))
}

fn index(p: I64Vec3) -> usize {
    let v = p.rem_euclid(I64Vec3::splat(SIDE));
    (v.x + SIDE * (v.z + SIDE * v.y)) as usize
}

impl World {
    pub fn get(&self, p: I64Vec3) -> Block {
        self.chunk_blocks(chunk_of(p))
            .map_or(Block::AIR, |c| c[index(p)])
    }

    pub fn solid(&self, p: I64Vec3) -> bool {
        self.get(p).is_solid()
    }

    pub fn set(&mut self, p: I64Vec3, block: Block) {
        if !(MIN_Y..=MAX_Y).contains(&p.y) {
            return;
        }
        let key = chunk_of(p);
        if let Some(branches) = self.branches.get_mut(&key.xz()) {
            branches.remove(&p);
        }
        self.chunk_mut(key)[index(p)] = block;
    }

    fn chunk_mut(&mut self, key: I64Vec3) -> &mut Chunk {
        self.chunks.entry(key).or_insert_with(|| {
            self.columns
                .entry(I64Vec2::new(key.x, key.z))
                .or_default()
                .push(key);
            if self.seed.is_some() && deep(key) {
                Box::new(STONE)
            } else {
                Box::new([Block::AIR; VOLUME])
            }
        })
    }

    /// Blocks in x-major order: x + SIDE * (z + SIDE * y).
    pub fn chunk_blocks(&self, key: I64Vec3) -> Option<&[Block]> {
        if let Some(chunk) = self.chunks.get(&key) {
            return Some(chunk.as_slice());
        }
        // All untouched rock shares one immutable chunk, even 32 km down.
        (self.seed.is_some() && deep(key) && self.is_loaded(key.xz())).then_some(&STONE)
    }

    pub fn loaded_columns(&self) -> impl Iterator<Item = I64Vec2> + '_ {
        self.columns.keys().copied()
    }

    pub fn is_loaded(&self, column: I64Vec2) -> bool {
        self.columns.contains_key(&column)
    }

    /// Return the current edits (including removals) even for evicted terrain.
    pub fn column_edits(&self, column: I64Vec2) -> impl Iterator<Item = (I64Vec3, Block)> + '_ {
        self.edits
            .get(&column)
            .into_iter()
            .flatten()
            .map(|(&cell, &block)| (cell, block))
    }

    pub fn column_keys(&self, column: I64Vec2) -> impl Iterator<Item = I64Vec3> + '_ {
        self.columns.get(&column).into_iter().flat_map(move |keys| {
            let extra = self
                .exposed
                .get(&column)
                .into_iter()
                .flatten()
                .filter(|key| !self.chunks.contains_key(key));
            keys.iter().chain(extra).copied()
        })
    }

    /// Highest solid cell at this location, skipping gaps between built levels.
    /// Digging through the bottom of a chunk indexes the exposed rock beneath.
    pub fn surface_y(&self, x: i64, z: i64) -> Option<i64> {
        let column = I64Vec2::new(x.div_euclid(SIDE), z.div_euclid(SIDE));
        // Find the chunk once per layer of 16 cells. The biome picker
        // samples thousands of these columns while checking sight lines.
        let first = index(I64Vec3::new(x, 0, z));
        let stride = (SIDE * SIDE) as usize;
        self.column_keys(column)
            .filter_map(|key| {
                let blocks = self.chunk_blocks(key)?;
                let y = (0..SIDE)
                    .rev()
                    .find(|&j| blocks[first + j as usize * stride].is_solid())?;
                Some(key.y * SIDE + y)
            })
            .max()
    }

    /// Unlike set(), remember player changes even when the terrain is evicted.
    pub fn set_edit(&mut self, p: I64Vec3, block: Block) {
        for (cell, value, grain) in self.plan_edit(p, block) {
            self.set_saved_edit(cell, value, grain);
        }
    }

    /// Replay authoritative placements, including partial or unordered snapshots.
    /// Never infer an axis from neighbors that may not have arrived yet.
    pub fn set_saved_edit(&mut self, p: I64Vec3, block: Block, grain: u32) {
        if !in_bounds(p) {
            return;
        }
        let key = chunk_of(p);
        let column = key.xz();
        if grain != 0 && block.mapping() == Mapping::Connected {
            self.grains.insert(p, grain);
        } else {
            self.grains.remove(&p);
        }
        let previous = self.edits.entry(column).or_default().insert(p, block);
        self.growth.track(p, previous, block);
        if self.seed.is_some() {
            if p.y <= FLOOR && (!block.is_solid() || block.shape() != Shape::Cube) {
                for axis in I64Vec3::AXES {
                    for neighbor in [chunk_of(p - axis), chunk_of(p + axis)] {
                        if neighbor != key && deep(neighbor) {
                            self.exposed
                                .entry(neighbor.xz())
                                .or_default()
                                .insert(neighbor);
                        }
                    }
                }
            }
            if !self.is_loaded(column) {
                return;
            }
        }
        // A late snapshot can replace already generated ground. Match
        // wild_plant's ground check, preserving explicit plant edits.
        let above = p + I64Vec3::Y;
        if self.get(above).is_plant() && self.edited(above).is_none() {
            self.set(above, Block::AIR);
        }
        self.set(p, block);
    }

    pub fn unload_column(&mut self, column: I64Vec2) {
        self.branches.remove(&column);
        if let Some(keys) = self.columns.remove(&column) {
            for key in keys {
                self.chunks.remove(&key);
            }
        }
    }

    pub fn chunks(&self) -> impl Iterator<Item = I64Vec3> + '_ {
        self.chunks.keys().copied()
    }

    pub fn blocks(&self, key: I64Vec3) -> impl Iterator<Item = (I64Vec3, Block)> + '_ {
        self.chunk_blocks(key)
            .into_iter()
            .flat_map(|chunk| chunk.iter().enumerate())
            .filter(|(_, b)| **b != Block::AIR)
            .map(move |(i, b)| {
                let i = i as i64;
                (
                    key * SIDE + I64Vec3::new(i % SIDE, i / (SIDE * SIDE), i / SIDE % SIDE),
                    *b,
                )
            })
    }
}

/// Stable coordinate noise shared by terrain, vegetation and surface details.
pub fn noise(p: I64Vec3) -> u32 {
    // Mix all 64 bits of each axis before taking a 32-bit noise sample.
    // Wrapping arithmetic gives native and WebAssembly the same landscape.
    let x = (p.x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let y = (p.y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    let z = (p.z as u64).wrapping_mul(0x1656_67b1_9e37_79f9);
    let mut h = x ^ y.rotate_left(21) ^ z.rotate_left(42);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (h ^ (h >> 31)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negative_boundaries_roundtrip() {
        let mut world = World::default();
        for x in [-17, -16, -1, 0, 15, 16] {
            let p = I64Vec3::new(x, -1, 16);
            world.set(p, Block::STONE);
            assert!(
                world
                    .blocks(chunk_of(p))
                    .any(|(q, b)| q == p && b == Block::STONE)
            );
        }
        assert_eq!(world.chunks().count(), 4);
        assert!(!world.solid(I64Vec3::new(-2, -1, 16)));
    }
}
