//! Browser-independent voxel storage, generation, and player simulation.
mod islands;
pub mod player;

use glam::IVec3;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum Block {
    #[default]
    Air,
    Grass,
    Stone,
    Wood,
    Amber,
    Crystal,
    Brick,
    Soil,
    Red,
    Moss,
    Sand,
}

impl Block {
    pub const COUNT: usize = Self::Sand as usize + 1;
    pub const PALETTE: [Self; 6] = [
        Self::Grass,
        Self::Stone,
        Self::Wood,
        Self::Amber,
        Self::Crystal,
        Self::Brick,
    ];
}

pub const SIDE: i32 = 16;
const VOLUME: usize = (SIDE * SIDE * SIDE) as usize;
type Chunk = [Block; VOLUME];

#[derive(Default)]
pub struct World {
    chunks: HashMap<IVec3, Box<Chunk>>,
}

// Euclidean division keeps cells just west of zero in chunk -1.
pub fn chunk_of(p: IVec3) -> IVec3 {
    p.div_euclid(IVec3::splat(SIDE))
}

fn index(p: IVec3) -> usize {
    let v = p.rem_euclid(IVec3::splat(SIDE));
    (v.x + SIDE * (v.z + SIDE * v.y)) as usize
}

impl World {
    pub fn get(&self, p: IVec3) -> Block {
        self.chunks
            .get(&chunk_of(p))
            .map_or(Block::Air, |c| c[index(p)])
    }

    pub fn solid(&self, p: IVec3) -> bool {
        self.get(p) != Block::Air
    }

    pub fn set(&mut self, p: IVec3, block: Block) {
        let c = self
            .chunks
            .entry(chunk_of(p))
            .or_insert_with(|| Box::new([Block::Air; VOLUME]));
        c[index(p)] = block;
    }

    pub fn chunks(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.chunks.keys().copied()
    }

    pub fn blocks(&self, key: IVec3) -> impl Iterator<Item = (IVec3, Block)> + '_ {
        self.chunks
            .get(&key)
            .into_iter()
            .flat_map(|chunk| chunk.iter().enumerate())
            .filter(|(_, b)| **b != Block::Air)
            .map(move |(i, b)| {
                let i = i as i32;
                (
                    key * SIDE + IVec3::new(i % SIDE, i / (SIDE * SIDE), i / SIDE % SIDE),
                    *b,
                )
            })
    }
}

/// Stable coordinate noise shared by terrain, vegetation and surface details.
pub fn noise(p: IVec3) -> u32 {
    let [x, y, z] = p.as_uvec3().to_array();
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(2246822519) ^ z.wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^ (h >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negative_boundaries_roundtrip() {
        let mut world = World::default();
        for x in [-17, -16, -1, 0, 15, 16] {
            let p = IVec3::new(x, -1, 16);
            world.set(p, Block::Stone);
            assert!(
                world
                    .blocks(chunk_of(p))
                    .any(|(q, b)| q == p && b == Block::Stone)
            );
        }
        assert_eq!(world.chunks().count(), 4);
        assert!(!world.solid(IVec3::new(-2, -1, 16)));
    }
}
