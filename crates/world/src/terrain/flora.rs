//! Generate features from their roots, even when the root is outside the
//! loaded column. Every writer sees the same candidates in the same order.
use super::{Terrain, WATER_LEVEL, crown, outcrop, tree};
use crate::{Biome, Block, SIDE, World, vegetation::WILD_PLANT_ROLLS};
use glam::{I64Vec2, I64Vec3, i64vec2, i64vec3};

const REACH: i64 = 5;
const CELL: i64 = 8;
const UP: I64Vec3 = I64Vec3::Y;
const EAST: I64Vec3 = I64Vec3::X;
const SOUTH: I64Vec3 = I64Vec3::Z;

/// A low-detail tree preview for each eight-block feature cell. Use the
/// same candidate and species rules as decoration, without fitting slopes,
/// growing the tree or checking for edits.
pub fn distant_tree(seed: u32, grid: I64Vec2) -> Option<(I64Vec3, i64, Block)> {
    let edge = crate::HORIZONTAL_LIMIT / CELL;
    if grid.min_element() <= -edge || grid.max_element() >= edge {
        return None;
    }
    let (p, n) = Terrain(seed).candidate(grid)?;
    let site = super::terrain_point(seed, p);
    if site.elevation <= WATER_LEVEL {
        return None;
    }
    let root = i64vec3(p.x, site.elevation + 1, p.y);
    let (h, leaf) = tree_spec(site.biome, root.y, n)?;
    Some((root, h, leaf))
}

impl Terrain {
    fn candidate(&self, grid: I64Vec2) -> Option<(I64Vec2, u32)> {
        let n = self.hash(grid, 91);
        let p = grid * CELL + i64vec2(1 + i64::from(n % 6), 1 + i64::from(n / 6 % 6));
        // Keep a meadow on both banks and an open view of the sun.
        let meadow = p.x.abs() < 13 && (p.y - 4).abs() < 23;
        let clearing = (p.y - 4).abs() < 65 && (p.x + p.y / 12).abs() < 10;
        (!meadow && !clearing).then_some((p, n))
    }

    pub(super) fn decorate(&self, origin: I64Vec2, mut put: impl FnMut(I64Vec3, Block, I64Vec3)) {
        let near =
            |p: I64Vec2| p.cmpge(origin - REACH).all() && p.cmplt(origin + SIDE + REACH).all();
        // Framing trees and crystal markers leave both bridge approaches open.
        if near(i64vec2(0, 4)) {
            for bank in [1, 7] {
                for x in [-3, -2, 2, 3] {
                    let height = (self.hash(i64vec2(x, bank), 0) % 3) as i64;
                    for layer in 0..height {
                        put(
                            i64vec3(x, 4 - layer, if bank == 1 { 2 } else { 6 }),
                            Block::MOSS,
                            I64Vec3::ZERO,
                        );
                    }
                }
            }
        }
        for (x, z, h, color) in [
            (-10, 0, 6, Block::AMBER),
            (11, -3, 5, Block::RED),
            (10, 10, 6, Block::AMBER),
            (-11, 12, 5, Block::RED),
            (-5, 8, 0, Block::STONE),
            (5, 0, 0, Block::STONE),
        ] {
            let p = i64vec2(x, z);
            if near(p) {
                let root = i64vec3(x, self.height(p) + 1, z);
                let mut write = |cell, block| put(cell, block, root);
                if h == 0 {
                    outcrop(root, &mut write);
                } else {
                    tree(root, h, color, &mut write);
                }
            }
        }

        let lo = (origin - REACH).div_euclid(I64Vec2::splat(CELL));
        let hi = (origin + SIDE + REACH - 1).div_euclid(I64Vec2::splat(CELL));
        for gx in lo.x..=hi.x {
            for gz in lo.y..=hi.y {
                let Some((p, n)) = self.candidate(i64vec2(gx, gz)) else {
                    continue;
                };
                if !near(p) {
                    continue;
                }
                let (site, top) = self.surface_at(p);
                if top.shape().is_steep()
                    || site.elevation < WATER_LEVEL
                    || (site.elevation == WATER_LEVEL
                        && !matches!(site.biome, Biome::Coast | Biome::Wetlands))
                {
                    continue;
                }
                let root = i64vec3(p.x, site.elevation + 1, p.y);
                feature(root, site.biome, n, &mut |cell, block| {
                    put(cell, block, root)
                });
            }
        }
    }

    pub(super) fn understory(
        &self,
        world: &mut World,
        ground: I64Vec3,
        biome: Biome,
        gentle: bool,
    ) {
        use Biome::*;
        if biome == Meadows || (ground.x.abs() <= 16 && (ground.z - 4).abs() <= 22) {
            world.wild_plant(ground);
            return;
        }
        let p = ground + UP;
        let soil = world.get(ground);
        if !soil.supports_plant()
            || !world.get(p).is_air()
            || world.edited(ground).is_some()
            || world.edited(p).is_some()
        {
            return;
        }
        // Eligible sites must be level and unoccupied. All wild plants are
        // mature individual blocks and can be harvested like garden plants.
        let (grass, flower, mushroom, bush) = match biome {
            AutumnForest => (21, 7, 9, 6),
            PineForest => (13, 1, 8, 8),
            Savanna => (42, 2, 0, 5),
            Desert => (5, 0, 0, 28),
            Wetlands => (52, 4, 7, 3),
            TropicalForest => (32, 9, 7, 11),
            Coast => (25, 3, 0, 2),
            Mountains | Snowlands => (8, 3, 1, 1),
            Meadows => unreachable!(),
        };
        // Two- and four-cell slopes leave fewer flat patches.
        // On gentler terrain concentrate the understory on the remaining
        // level ground. The density test checks the overall 20% target
        // for grass and the other species separately.
        let rolls = if gentle {
            WILD_PLANT_ROLLS * 5 / 11
        } else {
            WILD_PLANT_ROLLS
        };
        let roll = self.hash(i64vec2(ground.x, ground.z), 373) % rolls;
        let species = if roll < grass {
            Block::LONG_GRASS
        } else if roll < grass + flower {
            Block::FLOWER
        } else if roll < grass + flower + mushroom {
            Block::MUSHROOM
        } else if roll < grass + flower + mushroom + bush {
            Block::BUSH
        } else {
            return;
        };
        world.set(p, Block::new(species.id(), 3, 0).unwrap());
    }
}

fn tree_spec(biome: Biome, y: i64, n: u32) -> Option<(i64, Block)> {
    use Biome::*;
    let roll = (n >> 8) % 100;
    let height = i64::from((n >> 16) % 4);
    Some(match biome {
        AutumnForest if roll < 86 => (
            4 + height,
            if n & 128 == 0 {
                Block::AMBER
            } else {
                Block::RED
            },
        ),
        PineForest if roll < 79 => (7 + height, Block::NEEDLES),
        Snowlands if roll < 43 => (7 + height, Block::SNOW),
        Mountains if roll < 12 && y < 24 => (5 + height, Block::NEEDLES),
        Savanna if roll < 35 => (4 + height / 2, Block::ACACIA),
        TropicalForest if roll < 92 => (7 + height, Block::LEAVES),
        Coast if roll < 26 => (5 + height / 2, Block::LEAVES),
        Wetlands if roll < 42 => (5 + height / 2, Block::LEAVES),
        Meadows if roll < 13 => (4 + height / 2, Block::AMBER),
        _ => return None,
    })
}

fn feature(root: I64Vec3, biome: Biome, n: u32, put: &mut impl FnMut(I64Vec3, Block)) {
    use Biome::*;
    let dir = [EAST, SOUTH, -EAST, -SOUTH][(n >> 24) as usize & 3];
    if let Some((h, leaf)) = tree_spec(biome, root.y, n) {
        match biome {
            PineForest | Snowlands | Mountains => pine(root, h, leaf == Block::SNOW, put),
            Savanna => acacia(root, h, dir, put),
            Coast => palm(root, h, dir, put),
            Wetlands => willow(root, h, put),
            TropicalForest => {
                tree(root, h, Block::LEAVES, put);
                let limb = root + UP * (h - 3);
                for j in 1..=2 {
                    put(limb + dir * j, Block::WOOD);
                }
                crown::foliage(limb + dir * 2, Block::LEAVES, true, put);
                // Vines hang from the lower bough, inside the root's halo.
                for d in [EAST, -EAST, SOUTH, -SOUTH] {
                    let start = limb + dir * 2 + d * 2;
                    for y in 1..=(h - 4) {
                        put(start - UP * y, Block::MOSS);
                    }
                }
            }
            _ => tree(root, h, leaf, put),
        }
        return;
    }
    let roll = (n >> 8) % 100;
    let height = i64::from((n >> 16) % 4);
    match biome {
        Desert if roll < 29 => cactus(root, 3 + height, dir, put),
        Desert if roll < 36 => {
            for i in [-1, 0, 1] {
                for y in -1..(2 + height - i64::abs(i) * 2) {
                    put(root + dir * i + UP * y, Block::SANDSTONE);
                }
            }
        }
        _ if roll >= 96 && matches!(biome, Mountains | Meadows | PineForest) => outcrop(root, put),
        _ => (),
    }
}

fn trunk(root: I64Vec3, h: i64, put: &mut impl FnMut(I64Vec3, Block)) {
    for y in -1..=h {
        put(root + UP * y, Block::WOOD);
    }
}

// Sample a rounded canopy at shared half-block corners. A two-cell
// chamfer around each tier keeps its outline distinct from cube terrain.
fn disk(r: i64, mut visit: impl FnMut(I64Vec3, [u8; 4])) {
    for x in -r..=r {
        for z in -r..=r {
            let mask = [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(i, j)| {
                let dx = (2 * x + i).abs();
                let dz = (2 * z + j).abs();
                let shell = dx.max(dz).max((dx + dz) * 2 / 3);
                ((2 * r + 1 - shell) / 2).clamp(0, 2) as u8
            });
            if mask == [0; 4] {
                continue;
            }
            visit(i64vec3(x, 0, z), mask);
        }
    }
}

fn canopy(center: I64Vec3, r: i64, leaf: Block, put: &mut impl FnMut(I64Vec3, Block)) {
    disk(r, |offset, mask| {
        let tile = Block::from_shallow(leaf, mask, false).unwrap_or(leaf);
        put(center + offset, tile);
    });
}

fn pine(root: I64Vec3, h: i64, snow: bool, put: &mut impl FnMut(I64Vec3, Block)) {
    trunk(root, h, put);
    let cap = if snow { Block::SNOW } else { Block::NEEDLES };
    for (dy, r) in [(-4, 3), (-2, 2), (0, 1)] {
        let base = root + UP * (h + dy);
        // Taper both sides of each bough towards the rim. A steeper
        // upper face leaves a flat central platform for the next tier.
        disk(r, |offset, mask| {
            let below = Block::from_shallow(Block::NEEDLES, mask, true).unwrap_or(Block::NEEDLES);
            let above = Block::from_heights(cap, mask.map(|n| n.min(1))).unwrap_or(cap);
            put(base + offset, below);
            put(base + UP + offset, above);
        });
    }
}

fn acacia(root: I64Vec3, h: i64, dir: I64Vec3, put: &mut impl FnMut(I64Vec3, Block)) {
    trunk(root, h - 1, put);
    for (d, y) in [(dir, h), (-dir, h - 1)] {
        let top = root + UP * y;
        put(top + d - UP, Block::WOOD);
        put(top + d, Block::WOOD);
        put(top + d * 2, Block::WOOD);
        canopy(top + d * 2, 3, Block::ACACIA, put);
        canopy(top + d * 2 + UP, 2, Block::ACACIA, put);
    }
}

fn cactus(root: I64Vec3, h: i64, dir: I64Vec3, put: &mut impl FnMut(I64Vec3, Block)) {
    for y in -1..h {
        put(root + UP * y, Block::CACTUS);
    }
    for (d, y) in [(dir, 1), (-dir, 2)] {
        if h <= y + 2 {
            continue;
        }
        for j in 1..=2 {
            put(root + UP * y + d * j, Block::CACTUS);
        }
        put(root + UP * (y + 1) + d * 2, Block::CACTUS);
    }
}

fn willow(root: I64Vec3, h: i64, put: &mut impl FnMut(I64Vec3, Block)) {
    trunk(root, h, put);
    let top = root + UP * h;
    for (y, r) in [(0, 4), (1, 3), (2, 2)] {
        canopy(top + UP * y, r, Block::LEAVES, put);
    }
    for d in [EAST, -EAST, SOUTH, -SOUTH] {
        let across = d.cross(UP);
        for i in -2..=2 {
            let bough = top + d * 3 + across * i;
            for y in 1..=2 + i64::from(crate::noise(bough) % 3) {
                put(bough - UP * y, Block::MOSS);
            }
        }
    }
}

fn palm(root: I64Vec3, h: i64, dir: I64Vec3, put: &mut impl FnMut(I64Vec3, Block)) {
    trunk(root, h - 2, put);
    let top = root + UP * h + dir;
    for y in 0..=2 {
        put(top - UP * y, Block::WOOD);
    }
    // Long, separately sloping fronds over the beach.
    for (i, d) in [-SOUTH, EAST, SOUTH, -EAST].into_iter().enumerate() {
        put(top + d, Block::LEAVES);
        put(top + d * 2, Block::LEAVES);
        for (step, shape) in [(3, crate::Shape::HighRamp), (4, crate::Shape::LowRamp)] {
            let tile = Block::LEAVES.with_shape(shape).unwrap();
            put(
                top + d * step,
                tile.with_orientation(((i as u8 + 2) % 4) * 4).unwrap(),
            );
        }
    }
    canopy(top + UP, 2, Block::LEAVES, put);
}

#[cfg(test)]
mod density_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3Swizzles;

    #[test]
    fn every_feature_fits_in_the_shared_decoration_halo() {
        let root = i64vec3(73, 10, -63);
        for (biome, expected) in Biome::ALL.into_iter().zip([
            Block::AMBER,
            Block::WOOD,
            Block::NEEDLES,
            Block::CACTUS,
            Block::ACACIA,
            Block::NEEDLES,
            Block::SNOW,
            Block::MOSS,
            Block::LEAVES,
            Block::LEAVES,
        ]) {
            let mut found = false;
            for i in 0..100 {
                let n = (i << 8) | ((i % 4) << 16) | ((i % 4) << 24);
                feature(root, biome, n, &mut |p, block| {
                    assert!(
                        (p - root).xz().abs().max_element() <= REACH,
                        "{biome:?} at {p}"
                    );
                    assert!(block.is_known() && block.is_solid());
                    found |= block.material() == expected;
                });
            }
            assert!(found, "missing {expected:?} in {biome:?}");
        }
    }

    #[test]
    fn cutting_wild_reeds_and_scrub_preserves_the_ground() {
        let mut world = World::seeded(42);
        for (column, ground, species) in [
            (i64vec2(-3, 9), Block::MUD, Block::LONG_GRASS),
            (i64vec2(-3, -7), Block::DRY_GRASS, Block::LONG_GRASS),
            (i64vec2(-3, -7), Block::DRY_GRASS, Block::BUSH),
        ] {
            world.load_column(column);
            let p = world
                .column_keys(column)
                .flat_map(|key| world.blocks(key))
                .find(|(p, b)| b.kind() == species && b.is_mature() && world.get(*p - UP) == ground)
                .expect("missing mature plant on its native ground")
                .0;
            world.set_edit(p, Block::AIR);
            world.unload_column(column);
            world.load_column(column);
            assert_eq!(world.get(p - UP), ground);
            assert!(world.get(p).is_air());
        }
    }

    #[test]
    fn a_pine_from_the_next_column_can_be_harvested_and_stays_cut() {
        let terrain = Terrain(42);
        let mut world = World::seeded(42);
        for x in -11..=-8 {
            let column = i64vec2(x, 9);
            let mut limb = None;
            terrain.decorate(column * SIDE, |p, b, root| {
                let at = |v: I64Vec3| v.xz().div_euclid(I64Vec2::splat(SIDE));
                if b.material() == Block::NEEDLES && at(p) == column && at(root) != column {
                    limb = Some((p, at(root)));
                }
            });
            if let Some((p, neighbor)) = limb {
                world.load_column(column);
                assert_eq!(world.get(p).material(), Block::NEEDLES);
                world.set_edit(p, Block::AIR);
                world.unload_column(column);
                world.load_column(neighbor);
                world.load_column(column);
                assert!(world.get(p).is_air());
                return;
            }
        }
        panic!("missing pine at a seam");
    }
}
