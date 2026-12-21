//! Walk-through plants occupy real cells. Generated plants are mature and
//! free of timers. Only newly planted, unfinished edits need a clock.
use super::{Block, World, in_bounds, noise, player::Hit};
use glam::{I64Vec3, IVec3};
use std::collections::HashMap;

const STAGE_SECONDS: u64 = 15;

// Species weights originally used 100 outcomes. Keeping their ranges in a
// roll of 500 retains one in five wild plants at the same sites and species.
pub(crate) const WILD_PLANT_ROLLS: u32 = 500;

impl Block {
    pub const fn is_plant(self) -> bool {
        self.id() >= Self::FLOWER.id() && self.id() <= Self::LONG_GRASS.id()
    }

    pub const fn is_solid(self) -> bool {
        !self.is_air() && !self.is_plant() && !self.is_water()
    }

    pub const fn is_mature(self) -> bool {
        self.is_plant() && self.state() == 3
    }

    pub fn supports_plant(self) -> bool {
        matches!(self.shape(), crate::Shape::Cube)
            && matches!(
                self.kind(),
                Self::GRASS | Self::SOIL | Self::DRY_GRASS | Self::MUD
            )
            && self.rotate(IVec3::Y) == IVec3::Y
    }

    pub fn plant_height(self) -> f32 {
        let mature = match self.kind() {
            Self::FLOWER => 0.75,
            Self::MUSHROOM => 0.50,
            Self::BUSH => 0.81,
            Self::CROP => 0.94,
            Self::LONG_GRASS => 0.62,
            _ => return 0.,
        };
        0.22 + (mature - 0.22) * f32::from(self.state()) / 3.
    }

    pub fn plant_radius(self) -> f32 {
        let mature = match self.kind() {
            Self::FLOWER => 0.29,
            Self::MUSHROOM => 0.32,
            Self::BUSH => 0.47,
            Self::CROP => 0.38,
            Self::LONG_GRASS => 0.34,
            _ => return 0.,
        };
        0.18 + (mature - 0.18) * f32::from(self.state()) / 3.
    }
}

#[derive(Default)]
pub(super) struct Growth {
    seconds: u64,
    due: HashMap<I64Vec3, u64>,
}

impl Growth {
    pub(super) fn track(&mut self, p: I64Vec3, old: Option<Block>, block: Block) {
        if block.is_plant() && !block.is_mature() {
            let mut due = self.seconds.saturating_add(STAGE_SECONDS);
            if let Some(previous) = old
                && previous.kind() == block.kind()
                && previous.state() <= block.state()
                && let Some(&next) = self.due.get(&p)
            {
                let elapsed = u64::from(block.state() - previous.state()) * STAGE_SECONDS;
                due = next.saturating_add(elapsed);
            }
            self.due.insert(p, due);
        } else if old.is_some_and(Block::is_plant) {
            self.due.remove(&p);
        }
    }
}

impl World {
    /// Only decorate original, level turf. Edited plant cells (including
    /// harvested air) take precedence whenever the column is regenerated.
    pub(super) fn wild_plant(&mut self, ground: I64Vec3) {
        let p = ground + I64Vec3::Y;
        let roll = noise(ground) ^ self.seed.unwrap_or_default().wrapping_mul(0x9e37_79b9);
        let kind = match roll % WILD_PLANT_ROLLS {
            0..=7 => Block::FLOWER,
            8..=9 => Block::MUSHROOM,
            10 => Block::BUSH,
            11..=45 => Block::LONG_GRASS,
            _ => return,
        };
        // Keep both starting locations and the bridge approaches clear.
        if (p.x.abs() <= 2 && (-3..=11).contains(&p.z))
            || self.get(ground) != Block::GRASS
            || !self.get(p).is_air()
            || self.edited(ground).is_some()
            || self.edited(p).is_some()
        {
            return;
        }
        self.set(p, Block::new(kind.id(), 3, 0).unwrap());
    }

    /// Resolve a ray hit identically in solo play and on the server. A solid
    /// block replaces a plant in its cell. Planting requires empty ground.
    pub fn edit_target(&self, hit: Hit, block: Block) -> Option<I64Vec3> {
        if hit.normal == I64Vec3::ZERO || !block.is_editable() {
            return None;
        }
        let current = self.get(hit.block);
        // A scoop ray can select a river cell or a spring. Flow can only
        // change by redirecting it or removing its source.
        if current.is_air() || current.is_flowing() {
            return None;
        }
        if block.is_air() {
            return in_bounds(hit.block).then_some(hit.block);
        }
        let p = if current.is_plant() || current.is_water() {
            hit.block
        } else {
            hit.block + hit.normal
        };
        if !in_bounds(p) || self.solid(p) {
            return None;
        }
        if block.is_plant() && (!self.get(p).is_air() || !self.get(p - I64Vec3::Y).supports_plant())
        {
            return None;
        }
        Some(p)
    }

    /// Advance only the local or authoritative clock. Return a proposed
    /// batch, retaining deadlines until committed via set_saved_edit, so a
    /// failed database transaction can retry without losing a growth event.
    pub fn advance_growth(&mut self, elapsed_seconds: u64) -> Vec<(I64Vec3, Block, u32)> {
        self.growth.seconds = self.growth.seconds.saturating_add(elapsed_seconds);
        let now = self.growth.seconds;
        self.growth
            .due
            .iter()
            .filter_map(|(&p, &due)| {
                if due > now {
                    return None;
                }
                let plant = self.edited(p)?;
                let steps = 1 + (now - due) / STAGE_SECONDS;
                let stage = (u64::from(plant.state()) + steps).min(3) as u8;
                Some((p, Block::new(plant.id(), stage, 0)?, 0))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Block, MAX_Y, Shape, chunk_of,
        player::{Player, Position, raycast},
    };
    use glam::{I64Vec2, Vec3, Vec3Swizzles, i64vec3, vec3};

    #[test]
    fn plant_ids_preserve_all_original_blocks_and_enforce_valid_stages() {
        assert_eq!(Block::COUNT, 25);
        for (i, seed) in Block::PLANTS.into_iter().enumerate() {
            assert_eq!(seed.id(), 19 + i as u16);
            assert_eq!(Block::PALETTE[6 + i], seed);
            for state in 0..=3 {
                let b = Block::new(seed.id(), state, 0).unwrap();
                assert_eq!(Block::from_raw(b.raw()), Some(b));
                assert!(b.is_known() && b.is_plant() && !b.is_solid() && !b.is_air());
                assert_eq!(b.heights(), [0; 4]);
                assert_eq!(b.thickness(0.5, 0.5), 0.);
                assert_eq!(b.material(), seed);
                assert_eq!(b.is_editable(), state == 0);
                assert_eq!(b.is_mature(), state == 3);
                for shape in Shape::ALL {
                    assert_eq!(b.with_shape(shape).is_some(), shape == Shape::Cube);
                }
            }
            assert!(Block::new(seed.id(), 0, 1).is_none());
            assert!(Block::new(seed.id(), 4, 0).is_none());
            assert!(Block::from_heights(seed, [1; 4]).is_none());
        }
        assert!(!Block::new(Block::COUNT as u16, 0, 0).unwrap().is_known());
    }

    #[test]
    fn planting_needs_empty_supported_space_and_cannot_place_mature_plants() {
        let mut world = World::default();
        let base = I64Vec3::ZERO;
        let p = I64Vec3::Y;
        let hit = Hit {
            block: base,
            normal: I64Vec3::Y,
        };
        for ground in [
            Block::STONE,
            Block::AIR,
            Block::GRASS.with_shape(Shape::Ramp).unwrap(),
            Block::new(1, 0, 2).unwrap(),
        ] {
            world.set(base, ground);
            assert_eq!(world.edit_target(hit, Block::FLOWER), None);
        }
        for ground in [Block::GRASS, Block::SOIL, Block::DRY_GRASS, Block::MUD] {
            world.set(base, ground);
            for plant in Block::PLANTS {
                assert_eq!(world.edit_target(hit, plant), Some(p));
                assert_eq!(
                    world.edit_target(hit, Block::new(plant.id(), 3, 0).unwrap()),
                    None
                );
            }
        }
        world.set_edit(p, Block::CROP);
        assert_eq!(world.edit_target(hit, Block::BUSH), None);
        let seedling = Hit {
            block: p,
            normal: I64Vec3::Y,
        };
        assert_eq!(world.edit_target(seedling, Block::BUSH), None);
        assert_eq!(world.edit_target(seedling, Block::WOOD), Some(p));
        assert_eq!(world.edit_target(seedling, Block::AIR), Some(p));
        let high = base.with_y(MAX_Y);
        world.set(high, Block::GRASS);
        assert_eq!(
            world.edit_target(Hit { block: high, ..hit }, Block::BUSH),
            None
        );
    }

    #[test]
    fn plants_can_be_aimed_at_or_walked_through_beyond_double_precision() {
        let mut world = World::default();
        let p = i64vec3(1 << 60, 16, -(1 << 60));
        for z in -2..=2 {
            world.set(p + i64vec3(0, -1, z), Block::GRASS);
        }
        let ray = |world: &World, x, height| {
            let from = Position::new(p, vec3(x, height, 1.5));
            raycast(world, from, Vec3::NEG_Z, 2.).map(|hit| hit.block)
        };
        let down = |world: &World, x| {
            let from = Position::new(p, vec3(x, 1.6, 0.5));
            raycast(world, from, Vec3::NEG_Y, 2.).unwrap().block
        };
        for plant in Block::PLANTS {
            world.set_edit(p, plant);
            assert_eq!(ray(&world, 0.5, 0.1), Some(p));
            assert_eq!(ray(&world, 0.5, 0.4), None);
            assert_eq!(down(&world, 0.5), p);
            assert_eq!(down(&world, 0.01), p - I64Vec3::Y);
            let mature = Block::new(plant.id(), 3, 0).unwrap();
            world.set_saved_edit(p, mature, 0);
            assert_eq!(ray(&world, 0.5, 0.4), Some(p));
            assert!(!world.solid(p));
            assert_eq!(world.surface_y(p.x, p.z), Some(p.y - 1));
            let mut player = Player::new(Position::new(p, vec3(0.5, 0., 1.5)));
            for _ in 0..30 {
                player.step(&world, Vec3::NEG_Z, false, false, 1. / 60.);
                assert!(!player.overlaps_block(p, mature));
                assert!(player.grounded);
            }
            assert!(player.feet.relative_to(p).z < 0.);
        }
    }

    #[test]
    fn growth_follows_each_plant_across_eviction_and_cancels_when_uprooted() {
        let mut world = World::seeded(42);
        let p = i64vec3(-16, 112, 16);
        let q = p + I64Vec3::X;
        let column = chunk_of(p).xz();
        world.load_column(column);
        for cell in [p, q] {
            world.set_edit(cell - I64Vec3::Y, Block::GRASS);
        }
        world.set_edit(p, Block::CROP);
        assert!(world.advance_growth(14).is_empty());
        world.set_edit(q, Block::MUSHROOM);
        world.unload_column(column);
        let batch = world.advance_growth(3);
        assert_eq!(batch, [(p, Block::new(Block::CROP.id(), 1, 0).unwrap(), 0)]);
        // No commit yet. A retry should return the same changes.
        assert_eq!(world.advance_growth(0), batch);
        for (cell, block, grain) in batch {
            world.set_saved_edit(cell, block, grain);
        }
        world.set_edit(q - I64Vec3::Y, Block::AIR);
        let batch = world.advance_growth(13);
        assert_eq!(batch, [(p, Block::new(Block::CROP.id(), 2, 0).unwrap(), 0)]);
        for (cell, block, grain) in batch {
            world.set_saved_edit(cell, block, grain);
        }
        world.load_column(column);
        assert_eq!(world.get(q), Block::AIR);
        assert_eq!(world.get(p).state(), 2);
        for (cell, block, grain) in world.advance_growth(15) {
            world.set_saved_edit(cell, block, grain);
        }
        assert!(world.get(p).is_mature());
        assert!(world.growth.due.is_empty());
        world.set_edit(p, Block::AIR);
        assert_eq!(world.get(p - I64Vec3::Y), Block::GRASS);
        assert!(world.advance_growth(100).is_empty());
    }

    #[test]
    fn replaying_ground_edits_clears_only_generated_plants() {
        let mut world = World::islands();
        let plant = world
            .chunks()
            .flat_map(|key| world.blocks(key))
            .find(|(_, block)| block.is_plant())
            .unwrap()
            .0;
        let ground = plant - I64Vec3::Y;
        world.set_saved_edit(ground, Block::AIR, 0);
        assert_eq!(world.get(plant), Block::AIR);
        // The two records of a player-grown plant can arrive in either order.
        world.set_saved_edit(plant, Block::CROP, 0);
        world.set_saved_edit(ground, Block::GRASS, 0);
        assert_eq!(world.get(plant), Block::CROP);
    }

    #[test]
    fn cutting_one_wild_grass_clump_leaves_turf_and_neighbor_intact() {
        let mut world = World::seeded(42);
        let p = i64vec3(-5, 6, -5);
        let column = chunk_of(p).xz();
        world.load_column(column);
        let neighbor = p + I64Vec3::Z;
        let turf = p - I64Vec3::Y;
        let grass = Block::new(Block::LONG_GRASS.id(), 3, 0).unwrap();
        assert_eq!(world.get(p), grass);
        assert_eq!(world.get(neighbor), grass);
        let eye = Position::new(p, vec3(0.5, 1.62, 0.5));
        let aim = |w: &World| raycast(w, eye, Vec3::NEG_Y, 3.).unwrap();
        let hit = aim(&world);
        assert_eq!(world.edit_target(hit, Block::AIR), Some(p));
        assert_eq!(world.edit_target(hit, Block::STONE), Some(p));
        world.set_edit(p, Block::AIR);
        assert_eq!(aim(&world).block, turf);
        assert!(world.advance_growth(90).is_empty());
        world.unload_column(column);
        world.load_column(column);
        assert_eq!(world.get(p), Block::AIR);
        assert_eq!(world.get(turf), Block::GRASS);
        assert_eq!(world.get(neighbor), grass);
        assert_eq!(world.edit_target(aim(&world), Block::LONG_GRASS), Some(p));
        world.set_edit(p, Block::LONG_GRASS);
        world.set_edit(turf, Block::AIR);
        assert_eq!(world.get(p), Block::AIR);
        assert!(world.advance_growth(45).is_empty());
        assert_eq!(world.get(neighbor), grass);
    }

    #[test]
    fn wild_plants_are_repeatable_and_harvested_air_survives_regeneration() {
        let mut world = World::seeded(42);
        let key = I64Vec2::ZERO;
        let plants = |world: &World| {
            world
                .column_keys(key)
                .flat_map(|k| world.blocks(k))
                .filter(|(_, b)| b.is_plant())
                .collect::<HashMap<_, _>>()
        };
        world.load_column(key);
        let first = plants(&world);
        assert!(!first.is_empty() && world.growth.due.is_empty());
        for (&cell, &plant) in &first {
            assert!(plant.is_mature() && plant.kind() != Block::CROP);
            assert_eq!(world.get(cell - I64Vec3::Y), Block::GRASS);
        }
        world.unload_column(key);
        world.load_column(key);
        assert_eq!(plants(&world), first);
        let cell = *first.keys().next().unwrap();
        world.set_edit(cell, Block::AIR);
        world.unload_column(key);
        world.load_column(key);
        assert_eq!(world.get(cell), Block::AIR);
        assert_eq!(world.get(cell - I64Vec3::Y), Block::GRASS);
        assert_eq!(plants(&world).len() + 1, first.len());
        let islands = World::islands();
        assert!(islands.chunks().any(|k| {
            islands
                .blocks(k)
                .any(|(_, b)| b.kind() == Block::LONG_GRASS && b.is_mature())
        }));
    }
}
