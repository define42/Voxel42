//! Generated water is still. A placed spring feeds at most seven steps of
//! flow. Each ordinary edit computes a final batch, so clients never need
//! to run a second simulation when loading a snapshot or replaying a save.
use crate::{Block, Shape, WATER_LEVEL, World, in_bounds};
use glam::{I64Vec3, IVec3};
use std::collections::{HashMap, VecDeque};

pub(super) const LAST_STATE: u8 = 8;
const SIDES: [I64Vec3; 4] = [I64Vec3::NEG_X, I64Vec3::X, I64Vec3::NEG_Z, I64Vec3::Z];

impl Block {
    pub const fn is_water(self) -> bool {
        self.id() == Self::WATER.id()
    }

    pub const fn is_flowing(self) -> bool {
        self.is_water() && self.state() >= 2
    }

    /// Exposed surface as a fraction of a cell. The first state after a
    /// spring is one step lower. Submerged cells use World::water_height.
    pub fn water_height(self) -> f32 {
        if self.is_water() {
            0.875 * f32::from(LAST_STATE - self.state().saturating_sub(1)) / f32::from(LAST_STATE)
        } else {
            0.
        }
    }

    /// Upper extent of water in this cell, measured from its base. An
    /// upright slope can hold water over its low end without replacing
    /// the solid block. Both the mesh cache and physics use this rule.
    /// `sea_y` is the sea level relative to this cell for seeded worlds.
    pub fn water_fill(self, sea_y: Option<i64>, get: impl Fn(IVec3) -> Block) -> f32 {
        if self.is_water() {
            return if get(IVec3::Y).is_water() {
                1.
            } else {
                self.water_height()
            };
        }
        if self.shape() == Shape::Cube || self.inverted() {
            return 0.;
        }
        let above = get(IVec3::Y);
        if above.is_water() {
            return 1.;
        }
        // The upper wedge of a two-block bank is open over the entire
        // low end. Water above it must continue down to the lower bed,
        // even if neither layer touches a full water cell on its sides.
        if self.orientation() == above.orientation()
            && matches!(
                (self.shape(), above.shape()),
                (Shape::SteepLowRamp, Shape::SteepHighRamp)
                    | (Shape::SteepLowInner, Shape::SteepHighInner)
                    | (Shape::SteepLowOuter, Shape::SteepHighOuter)
            )
            && (get(2 * IVec3::Y).is_water()
                || above.bed_fill(sea_y == Some(1), |d| get(d + IVec3::Y)) > 0.)
        {
            return 1.;
        }
        self.bed_fill(sea_y == Some(0), get)
    }

    fn bed_fill(self, at_sea_level: bool, get: impl Fn(IVec3) -> Block) -> f32 {
        // Terrain stores a slope in its highest corner's cell. At sea
        // level even a continuous row of these cells can cross the water
        // plane without touching a full water cell (e.g. a shallow bay).
        if at_sea_level && matches!(self.material(), Self::SAND | Self::MUD) {
            return Self::WATER.water_height();
        }
        // Placed ramps and streams also share an open edge. Only actual
        // liquid cells supply a level, so a wet slope never feeds a flow.
        let mut fill = 0.0_f32;
        for side in SIDES {
            let d = side.as_ivec3();
            let b = get(d);
            if b.is_water() {
                let h = if get(d + IVec3::Y).is_water() {
                    1.
                } else {
                    b.water_height()
                };
                if self.edge_min_height(d) < h {
                    fill = fill.max(h);
                }
            }
        }
        fill
    }

    /// A channel may be open in the middle even if both endpoints are high.
    pub fn edge_min_height(self, normal: IVec3) -> f32 {
        let n = self.shape().subdivisions();
        (0..=n)
            .map(|i| self.edge_at(normal, i as f32 / n as f32)[1])
            .fold(1., f32::min)
    }

    fn feeds_water(self) -> bool {
        self.is_water() && self.state() > 0 && self.state() < LAST_STATE
    }

    fn floodable(self) -> bool {
        self.is_air() || self.is_plant() || self.is_flowing()
    }
}

impl World {
    /// For a partially submerged slope the wet interval starts at
    /// Block::surface_height(x, z) and ends at this level.
    pub fn water_height(&self, p: I64Vec3) -> f32 {
        self.get(p)
            .water_fill(self.seed.map(|_| WATER_LEVEL.saturating_sub(p.y)), |d| {
                self.get(p + d.as_i64vec3())
            })
    }

    pub(super) fn plan_water(&self, edits: &mut Vec<(I64Vec3, Block, u32)>) {
        let before = |p| self.edited(p).unwrap_or_else(|| self.get(p));
        // Most edits are dry. Only the edited cell, its upper neighbor
        // (which may gain or lose support), or a side can start a change.
        if !edits.iter().any(|&(p, block, _)| {
            block == Block::SPRING
                || before(p).feeds_water()
                || before(p + I64Vec3::Y).feeds_water()
                || SIDES.iter().any(|&d| before(p + d).feeds_water())
        }) {
            return;
        }

        let mut planned: HashMap<_, _> = edits.iter().map(|&(p, b, _)| (p, b)).collect();
        let mut work = VecDeque::new();
        for &(p, _, _) in edits.iter() {
            work.extend([p, p - I64Vec3::Y]);
            work.extend(SIDES.map(|d| p + d));
            work.extend(SIDES.map(|d| p + I64Vec3::Y + d));
        }
        // Only changed distances propagate. Each step costs one state, so
        // a loop with no surviving source necessarily runs dry. A change
        // travels at most 7 cells horizontally, plus a final neighbor check
        // and one read beyond it. This fits the existing chunk border.
        while let Some(p) = work.pop_front() {
            if !in_bounds(p) {
                continue;
            }
            let get = |q| planned.get(&q).copied().unwrap_or_else(|| before(q));
            let old = get(p);
            if !old.floodable() {
                continue;
            }
            let above = get(p + I64Vec3::Y);
            let mut distance = if above.feeds_water() {
                above.state()
            } else {
                LAST_STATE
            };
            for d in SIDES {
                let neighbor = get(p + d);
                if neighbor.feeds_water() && neighbor.state() < distance {
                    // A falling stream never spreads in midair.
                    let below = p + d - I64Vec3::Y;
                    if !in_bounds(below) || !get(below).floodable() {
                        distance = neighbor.state();
                    }
                }
            }
            let next = if distance < LAST_STATE {
                Block::new(Block::WATER.id(), distance + 1, 0).unwrap()
            } else if old.is_flowing() {
                Block::AIR
            } else {
                continue;
            };
            if next != old {
                planned.insert(p, next);
                work.push_back(p - I64Vec3::Y);
                work.extend(SIDES.map(|d| p + d));
            }
        }

        // A hole opened in a channel can fill immediately. Keep its final
        // value first, and send each other changed cell exactly once.
        for (p, block, _) in edits.iter_mut() {
            *block = planned.remove(p).unwrap();
        }
        let start = edits.len();
        edits.extend(
            planned
                .into_iter()
                .filter_map(|(p, b)| (b != before(p)).then_some((p, b, 0))),
        );
        edits[start..].sort_unstable_by_key(|(p, _, _)| p.to_array());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HORIZONTAL_LIMIT, MAX_Y, MIN_Y, Shape, chunk_of, player::Hit};
    use glam::{Vec3Swizzles, i64vec2, i64vec3};
    use std::collections::HashSet;

    #[test]
    fn only_a_spring_can_be_placed_and_only_standing_water_or_a_spring_can_be_scooped() {
        assert_eq!(Block::WATER.raw(), 24);
        assert_eq!(Block::PALETTE[11], Block::SPRING);
        let mut world = World::default();
        let p = I64Vec3::Y;
        let hit = Hit {
            block: p,
            normal: I64Vec3::Y,
        };
        let ground = Hit {
            block: I64Vec3::ZERO,
            ..hit
        };
        world.set(ground.block, Block::GRASS);
        let mut height = 1.;
        for state in 0..=31 {
            let raw = Block::WATER.raw() | (state << 16);
            assert!(Block::from_raw(raw | (1 << 21)).is_none());
            if state > u32::from(LAST_STATE) {
                assert!(Block::from_raw(raw).is_none());
                continue;
            }
            let b = Block::from_raw(raw).unwrap();
            assert!(b.is_known() && b.is_water() && !b.is_solid() && !b.is_plant());
            assert_eq!(b.material(), Block::WATER);
            assert!(b.with_shape(Shape::Ramp).is_none());
            assert_eq!(b.with_shape(Shape::Cube), Some(b));
            assert_eq!(b.is_editable(), state == 1);
            assert_eq!(b.is_flowing(), state > 1);
            assert_eq!(world.edit_target(ground, b), (state == 1).then_some(p));
            world.set(p, b);
            assert_eq!(
                world.edit_target(hit, Block::AIR),
                (state <= 1).then_some(p)
            );
            assert_eq!(world.edit_target(ground, Block::STONE), Some(p));
            assert_eq!(world.edit_target(ground, Block::FLOWER), None);
            assert!(b.water_height() > 0.);
            if state <= 1 {
                assert_eq!(b.water_height(), 0.875);
            } else {
                assert!(b.water_height() < height);
            }
            height = b.water_height();
        }
    }

    #[test]
    fn a_submerged_steep_bank_is_wet_all_the_way_to_the_lower_bed() {
        let mut world = World::seeded(42);
        let low = I64Vec3::Y * (WATER_LEVEL - 1);
        let high = low + I64Vec3::Y;
        for (lower, upper) in [
            (Shape::SteepLowRamp, Shape::SteepHighRamp),
            (Shape::SteepLowInner, Shape::SteepHighInner),
            (Shape::SteepLowOuter, Shape::SteepHighOuter),
        ] {
            for turn in [0, 4, 8, 12] {
                world.set(low, Block::shaped(Block::MUD.id(), 0, turn, lower).unwrap());
                world.set(
                    high,
                    Block::shaped(Block::SAND.id(), 0, turn, upper).unwrap(),
                );
                assert_eq!(world.water_height(high), 0.875);
                assert_eq!(world.water_height(low), 1.);
                // A vertical line through the low end meets a half-height
                // bed and stays wet through the join until sea level.
                let [x, z] =
                    [[0.25, 0.75], [0.25, 0.25], [0.75, 0.25], [0.75, 0.75]][usize::from(turn / 4)];
                let wet = |y| crate::player::in_water(&world, glam::vec3(x, y, z).into());
                assert!(!wet(low.y as f32 + 0.49));
                assert!(wet(low.y as f32 + 0.51) && wet(high.y as f32));
                assert!(wet(high.y as f32 + 0.87) && !wet(high.y as f32 + 0.88));
                // A sealed cap prevents water from reaching the lower bed.
                world.set(high, Block::SAND.with_shape(Shape::HalfSlab).unwrap());
                assert_eq!(world.water_height(low), 0.);
            }
        }
    }

    #[test]
    fn river_crosses_the_spawn_seam_and_scoops_survive_regeneration() {
        let mut world = World::seeded(42);
        for x in [-1, 0] {
            let column = i64vec2(x, 0);
            world.load_column(column);
            for z in 2..=6 {
                let surface = i64vec3(x, 3, z);
                assert_eq!(world.get(surface), Block::WATER);
                assert_eq!(world.water_height(surface), 0.875);
                assert_eq!(world.water_height(surface - I64Vec3::Y), 1.);
                assert_eq!(world.water_height(surface + I64Vec3::Y), 0.);
                assert!(world.surface_y(x, z).unwrap() < 0);
            }
            assert_eq!(world.column_edits(column).count(), 0);
            let surface = i64vec3(x, 3, 4);
            world.set_edit(surface, Block::AIR);
            world.unload_column(column);
            world.load_column(column);
            assert_eq!(world.get(surface), Block::AIR);
            assert_eq!(world.water_height(surface - I64Vec3::Y), 0.875);
            assert_eq!(world.column_edits(column).count(), 1);
        }
    }

    #[test]
    fn waterfalls_spread_only_on_support_and_drain_when_the_floor_opens() {
        let mut world = World::default();
        let floor = I64Vec3::NEG_Y;
        for x in -8..=8 {
            for z in -8..=8 {
                world.set(i64vec3(x, -1, z), Block::GRASS);
            }
        }
        world.set_edit(I64Vec3::X, Block::CROP);
        let source = I64Vec3::Y * 2;
        let edits = world.plan_edit(source, Block::SPRING);
        assert_eq!(edits[0], (source, Block::SPRING, 0));
        assert_eq!(
            edits.len(),
            edits.iter().map(|e| e.0).collect::<HashSet<_>>().len()
        );
        assert!(world.get(source).is_air());
        for (p, b, grain) in edits {
            world.set_saved_edit(p, b, grain);
        }
        assert!(world.advance_growth(60).is_empty());
        assert!(world.get(source + I64Vec3::X).is_air());
        assert_eq!(world.water_height(I64Vec3::Y), 1.);
        for x in -7i64..=7 {
            for z in -7i64..=7 {
                let b = world.get(i64vec3(x, 0, z));
                let steps = 2 + x.abs() + z.abs();
                if steps <= 7 {
                    assert!(b.is_flowing());
                    assert_eq!(b.state(), 1 + steps as u8);
                } else {
                    assert!(b.is_air());
                }
            }
        }
        let empty = world.plan_edit(floor, Block::AIR);
        assert_eq!(empty[0].0, floor);
        assert!(empty[0].1.is_flowing());
        world.set_edit(floor, Block::AIR);
        assert!(world.get(I64Vec3::X).is_air());
        assert!(world.get(source - I64Vec3::Y * 7).is_flowing());
        assert!(world.get(source - I64Vec3::Y * 8).is_air());
        world.set_edit(floor, Block::WOOD);
        assert!(world.get(I64Vec3::X).is_flowing());
        assert!(world.get(floor - I64Vec3::Y).is_air());
        world.set_edit(source, Block::AIR);
        assert!(
            world
                .chunks()
                .flat_map(|k| world.blocks(k))
                .all(|(_, b)| !b.is_water())
        );
    }

    #[test]
    fn joined_streams_divert_and_resolve_across_distant_seams_after_unordered_reload() {
        let origin = i64vec3(1 << 60, 100, -1);
        let left = origin - I64Vec3::X * 3;
        let right = origin + I64Vec3::X * 3;
        let columns =
            [left, right, left + I64Vec3::Z, right + I64Vec3::Z].map(|p| chunk_of(p).xz());
        let mut world = World::seeded(42);
        for column in columns {
            world.load_column(column);
        }
        for x in -11..=11 {
            for z in -8..=8 {
                world.set_saved_edit(origin + i64vec3(x, -1, z), Block::BRICK, 0);
            }
        }
        world.set_edit(left, Block::SPRING);
        world.set_edit(right, Block::SPRING);
        assert_eq!(world.get(origin).state(), 4);
        world.set_edit(origin - I64Vec3::X, Block::WOOD);
        world.set_edit(right, Block::AIR);
        assert_eq!(world.get(origin).state(), 6);
        assert_eq!(world.get(origin - I64Vec3::X), Block::WOOD);
        let mut restored = World::seeded(42);
        for col in columns.into_iter().rev() {
            for (p, b) in world.column_edits(col) {
                restored.set_saved_edit(p, b, world.grain(p));
            }
            restored.load_column(col);
        }
        assert_eq!(restored.get(origin), world.get(origin));
        let clear = restored.plan_edit(left, Block::AIR);
        assert_eq!(clear, world.plan_edit(left, Block::AIR));
        assert!(clear.iter().all(|(_, b, _)| b.is_air()));
        restored.set_edit(left, Block::AIR);
        assert!(restored.get(origin).is_air());
        assert_eq!(restored.get(origin - I64Vec3::X), Block::WOOD);
    }

    #[test]
    fn flow_respects_the_horizontal_and_vertical_limits() {
        for y in [MIN_Y, MAX_Y] {
            let source = i64vec3(-HORIZONTAL_LIMIT, y, HORIZONTAL_LIMIT);
            let edits = World::default().plan_edit(source, Block::SPRING);
            assert!(edits.len() > 1);
            assert!(edits.iter().all(|(p, b, _)| in_bounds(*p) && b.is_water()));
        }
    }
}
