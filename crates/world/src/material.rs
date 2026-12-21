//! Material coordinates are independent of shape and packed block state.
use super::{Block, World, chunk_of, in_bounds};
use glam::{I64Vec3, IVec2, IVec3, Vec3Swizzles};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mapping {
    Individual,
    Continuous,
    Connected,
}

impl Block {
    /// Includes the stepped and inverted pieces around a tree crown.
    pub const fn is_foliage(self) -> bool {
        matches!(
            self.material(),
            Self::AMBER | Self::RED | Self::NEEDLES | Self::LEAVES | Self::ACACIA
        )
    }

    pub const fn mapping(self) -> Mapping {
        match self.material() {
            Self::WOOD => Mapping::Connected,
            Self::GRASS
            | Self::BRICK
            | Self::CRYSTAL
            | Self::MOSS
            | Self::CACTUS
            | Self::STONE
            | Self::SOIL
            | Self::SAND
            | Self::SNOW
            | Self::DRY_GRASS
            | Self::MUD
            | Self::SANDSTONE => Mapping::Continuous,
            block if block.is_foliage() => Mapping::Continuous,
            _ => Mapping::Individual,
        }
    }

    fn joins(self, other: Self) -> bool {
        self.material() == other.material() && self.orientation() == other.orientation()
    }

    // Only project small differences, never the absolute 64-bit coordinates.
    fn cross_section(self, delta: I64Vec3) -> IVec2 {
        let d = delta.as_ivec3();
        IVec2::new(d.dot(self.rotate(IVec3::X)), d.dot(self.rotate(IVec3::Z)))
    }
}

// Signed displacement from the trunk axis in the wood's local X/Z plane.
// Placed timber needs no extra entry for zero. The axial coordinate comes
// from the world. Generated trees keep zero as a marker for natural bark.
fn pack(v: IVec2) -> Option<u32> {
    let x = i16::try_from(v.x).ok()? as u16;
    let z = i16::try_from(v.y).ok()? as u16;
    Some(u32::from(x) | (u32::from(z) << 16))
}

fn unpack(grain: u32) -> IVec2 {
    IVec2::new(grain as i16 as i32, (grain >> 16) as i16 as i32)
}

fn adjacent(p: I64Vec3) -> impl Iterator<Item = I64Vec3> {
    I64Vec3::AXES.into_iter().flat_map(move |a| [p - a, p + a])
}

impl World {
    /// Includes saved edits in non-resident columns, needed by subscriptions.
    pub fn grain(&self, p: I64Vec3) -> u32 {
        self.grains
            .get(&p)
            .copied()
            .or_else(|| self.tree_grain(p))
            .unwrap_or(0)
    }

    /// Generated wood has bark, including a trunk with zero axis offset.
    /// Replacing the cell clears this entry even if the wood ID is unchanged.
    pub fn tree_grain(&self, p: I64Vec3) -> Option<u32> {
        self.branches.get(&chunk_of(p).xz())?.get(&p).copied()
    }

    pub(super) fn branch(&mut self, p: I64Vec3, root: I64Vec3) {
        let offset = Block::WOOD.cross_section(p - root);
        self.branches
            .entry(chunk_of(p).xz())
            .or_default()
            .insert(p, pack(offset).unwrap());
    }

    pub(super) fn edited(&self, p: I64Vec3) -> Option<Block> {
        self.edits.get(&chunk_of(p).xz())?.get(&p).copied()
    }

    /// The first placement fixes the axis. Removal (even of the centre)
    /// never changes a surviving cell. Plan first so the server can commit
    /// the complete change atomically before making it visible.
    /// Load the nine-block horizontal margin around p for spring flow.
    pub fn plan_edit(&self, p: I64Vec3, block: Block) -> Vec<(I64Vec3, Block, u32)> {
        let mut edits = vec![(p, block, 0)];
        if !in_bounds(p) {
            return Vec::new();
        }
        // Removing the ground also uproots its plant in the same save batch.
        if !block.supports_plant() {
            let above = p + I64Vec3::Y;
            if self
                .edited(above)
                .unwrap_or_else(|| self.get(above))
                .is_plant()
            {
                edits.push((above, Block::AIR, 0));
            }
        }
        self.plan_water(&mut edits);
        if block.mapping() != Mapping::Connected {
            return edits;
        }
        let mut groups: Vec<Group> = Vec::new();
        for q in adjacent(p) {
            let neighbor = self.edited(q).unwrap_or_else(|| self.get(q));
            if !block.joins(neighbor) {
                continue;
            }
            let offset = unpack(self.grain(q)) + block.cross_section(p - q);
            let Some(grain) = pack(offset) else { continue };
            if let Some(group) = groups.iter_mut().find(|g| g.grain == grain) {
                group.cells.push(q);
            } else {
                groups.push(Group {
                    grain,
                    cells: vec![q],
                    fixed: false,
                });
            }
        }
        if groups.is_empty() {
            return edits;
        }
        // Extending a single trunk only touches the six immediate neighbors.
        if groups.len() == 1 {
            edits[0].2 = groups[0].grain;
            return edits;
        }

        // A bridge between different axes has to pick one. Prefer existing
        // trees, then the larger build. Never rewrite a generated feature.
        for group in &mut groups {
            group.collect(self, p, block);
        }
        let keep = groups
            .iter()
            .max_by_key(|g| (g.fixed, g.cells.len()))
            .unwrap()
            .grain;
        edits[0].2 = keep;
        for group in groups {
            if group.grain == keep || group.fixed {
                continue;
            }
            let start = edits.len();
            for cell in group.cells {
                let Some(grain) = pack(unpack(keep) + block.cross_section(cell - p)) else {
                    // A cross-section wider than signed offsets can express
                    // keeps its original second centre, never a partial rewrite.
                    edits.truncate(start);
                    break;
                };
                edits.push((cell, self.edited(cell).unwrap(), grain));
            }
        }
        edits
    }
}

struct Group {
    grain: u32,
    cells: Vec<I64Vec3>,
    fixed: bool,
}

impl Group {
    fn collect(&mut self, world: &World, p: I64Vec3, block: Block) {
        // Bound both room work and the number of corrections per merge.
        // Two very large independent builds may keep separate centres.
        const LIMIT: usize = 4096;
        let mut seen: HashSet<_> = self.cells.iter().copied().collect();
        let mut index = 0;
        while index < self.cells.len() {
            let cell = self.cells[index];
            if self.cells.len() > LIMIT || world.edited(cell).is_none() {
                self.fixed = true;
                return;
            }
            index += 1;
            for q in adjacent(cell) {
                if q == p || !seen.insert(q) {
                    continue;
                }
                // Only walk saved changes. A distant generated column might
                // be resident for one player but evicted for another.
                let Some(neighbor) = world.edited(q) else {
                    continue;
                };
                if block.joins(neighbor)
                    && unpack(world.grain(q)) + block.cross_section(p - q) == unpack(self.grain)
                {
                    self.cells.push(q);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HORIZONTAL_LIMIT, Shape};
    use glam::{I64Vec2, i64vec2, i64vec3};

    #[test]
    fn shapes_share_their_material_mapping() {
        for shape in Shape::ALL {
            for leaf in [
                Block::AMBER,
                Block::RED,
                Block::NEEDLES,
                Block::LEAVES,
                Block::ACACIA,
            ] {
                let piece = leaf.with_shape(shape).unwrap();
                assert!(piece.is_foliage());
                assert_eq!(piece.mapping(), Mapping::Continuous);
            }
            for ground in [
                Block::BRICK,
                Block::CRYSTAL,
                Block::MOSS,
                Block::CACTUS,
                Block::GRASS,
                Block::STONE,
                Block::SOIL,
                Block::SAND,
                Block::SNOW,
                Block::DRY_GRASS,
                Block::MUD,
                Block::SANDSTONE,
            ] {
                assert_eq!(
                    ground.with_shape(shape).unwrap().mapping(),
                    Mapping::Continuous
                );
            }
            assert_eq!(
                Block::WOOD.with_shape(shape).unwrap().mapping(),
                Mapping::Connected
            );
        }
    }

    #[test]
    fn nine_blocks_share_one_axis_in_all_24_orientations() {
        for rotation in 0..24 {
            let wood = Block::new(3, 0, rotation).unwrap();
            let origin = i64vec3(HORIZONTAL_LIMIT - 31, 16, -HORIZONTAL_LIMIT + 31);
            let at = |x, y, z| origin + wood.rotate(IVec3::new(x, y, z)).as_i64vec3();
            let mut world = World::default();
            let square = [
                (0, 0),
                (1, 0),
                (-1, 0),
                (0, -1),
                (0, 1),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ];
            for (x, z) in square {
                world.set_edit(at(x, 0, z), wood);
            }
            world.set_edit(origin, Block::AIR);
            world.set_edit(at(1, 1, -1), wood);
            assert_eq!(unpack(world.grain(at(1, 1, -1))), IVec2::new(1, -1));
            for (x, z) in square {
                let cell = at(x, 0, z);
                assert_eq!(unpack(world.grain(cell)), IVec2::new(x, z));
                assert_eq!(
                    world.get(cell),
                    if cell == origin { Block::AIR } else { wood }
                );
            }
            world.set_edit(origin, wood);
            assert_eq!(world.grain(origin), 0);
            world.set_edit(at(1, 1, -1), Block::STONE);
            assert_eq!(world.grain(at(1, 1, -1)), 0);
        }
    }

    #[test]
    fn only_face_neighbors_with_matching_orientation_join() {
        let p = I64Vec3::ZERO;
        let mut world = World::default();
        world.set_edit(p, Block::WOOD);
        let diagonal = I64Vec3::X + I64Vec3::Z;
        world.set_edit(diagonal, Block::WOOD);
        assert_eq!(world.grain(diagonal), 0);
        let turned = Block::new(3, 0, 4).unwrap();
        world.set_edit(I64Vec3::X, turned);
        assert_eq!(world.grain(I64Vec3::X), 0);
        let slope = Block::new(3, 31, 0)
            .unwrap()
            .with_shape(Shape::Ramp)
            .unwrap();
        world.set_edit(I64Vec3::NEG_X, slope);
        assert_eq!(unpack(world.grain(I64Vec3::NEG_X)), IVec2::NEG_X);
        assert_eq!(world.get(I64Vec3::NEG_X), slope);
        world.set_edit(I64Vec3::NEG_X, Block::AIR);
        assert!(world.grains.is_empty());
    }

    #[test]
    fn connecting_builds_across_evicted_columns_aligns_the_smaller_group() {
        let mut world = World::seeded(42);
        let p = |x| i64vec3(x, 100, -1);
        for x in (-19..0).chain(1..=16) {
            world.set_edit(p(x), Block::WOOD);
        }
        let changes = world.plan_edit(p(0), Block::WOOD);
        assert_eq!(changes.len(), 17);
        for (cell, block, grain) in changes {
            world.set_saved_edit(cell, block, grain);
        }
        for x in -19..=16 {
            assert_eq!(unpack(world.grain(p(x))), IVec2::new(x as i32 + 19, 0));
        }
        let mut restored = World::seeded(42);
        for x in (-19..=16).rev() {
            restored.set_saved_edit(p(x), Block::WOOD, world.grain(p(x)));
        }
        for col in [i64vec2(1, -1), i64vec2(-1, -1), i64vec2(0, -1)] {
            restored.load_column(col);
            restored.unload_column(col);
            restored.load_column(col);
        }
        assert_eq!(restored.grains, world.grains);
        assert_eq!(restored.get(p(16)), Block::WOOD);
    }

    #[test]
    fn joining_two_large_trunks_does_not_rewrite_or_split_either() {
        let mut world = World::seeded(42);
        for x in [-1, 1] {
            for y in 0..4097 {
                world.set_saved_edit(i64vec3(x, y, 0), Block::WOOD, 0);
            }
        }
        let changes = world.plan_edit(I64Vec3::ZERO, Block::WOOD);
        assert_eq!(changes.len(), 1);
        assert_eq!(unpack(changes[0].2).abs(), IVec2::X);
    }

    #[test]
    fn displacement_limits_never_wrap_to_the_other_side_of_a_trunk() {
        for (limit, step) in [(i16::MIN, -1), (i16::MAX, 1)] {
            let mut world = World::default();
            let offset = IVec2::new(i32::from(limit), 0);
            world.set_saved_edit(I64Vec3::ZERO, Block::WOOD, pack(offset).unwrap());
            world.set_edit(I64Vec3::X * step, Block::WOOD);
            assert_eq!(world.grain(I64Vec3::X * step), 0);
            assert_eq!(unpack(world.grain(I64Vec3::ZERO)), offset);
        }
    }

    #[test]
    fn trunk_and_placed_timber_keep_their_finish_across_reload() {
        let mut world = World::seeded(42);
        let column = i64vec2(-1, 0);
        world.load_column(column);
        let trunk = world
            .column_keys(column)
            .flat_map(|key| world.blocks(key))
            .find_map(|(p, b)| (b == Block::WOOD && p.x == -10 && p.z == 0).then_some(p))
            .unwrap();
        assert_eq!(world.tree_grain(trunk), Some(0));
        world.unload_column(column);
        assert_eq!(world.tree_grain(trunk), None);
        world.load_column(column);
        assert_eq!(world.tree_grain(trunk), Some(0));
        world.set_saved_edit(trunk, Block::WOOD, 0);
        assert_eq!(world.tree_grain(trunk), None);
        world.unload_column(column);
        world.load_column(column);
        assert_eq!(world.get(trunk), Block::WOOD);
        assert_eq!(world.grain(trunk), 0);
        assert_eq!(world.tree_grain(trunk), None);
    }

    #[test]
    fn generated_branch_uses_its_trunk_across_a_seam_and_yields_to_edits() {
        let mut world = World::seeded(42);
        let north = I64Vec2::NEG_ONE;
        world.load_column(north);
        let branch = world
            .column_keys(north)
            .flat_map(|key| world.blocks(key))
            .find_map(|(p, b)| (b == Block::WOOD && p.x == -10 && p.z == -1).then_some(p))
            .unwrap();
        assert_eq!(unpack(world.grain(branch)), IVec2::NEG_Y);
        assert!(world.tree_grain(branch).is_some());
        world.unload_column(north);
        assert!(world.branches.is_empty());
        world.load_column(north);
        assert_eq!(unpack(world.grain(branch)), IVec2::NEG_Y);
        world.set_saved_edit(branch, Block::WOOD, 0);
        assert_eq!(world.tree_grain(branch), None);
        world.unload_column(north);
        world.load_column(north);
        assert_eq!(world.grain(branch), 0);
        world.set_edit(branch, Block::AIR);
        assert_eq!(world.grain(branch), 0);
    }
}
