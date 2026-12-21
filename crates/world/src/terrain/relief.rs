//! Shared world-space vertices use quarter blocks. Each 4×4 patch fits in
//! the 17×17 lattice of one column, including its far row of vertices.
use super::{Climate, Terrain, WATER_LEVEL, beach, climate::Point};
use crate::{Block, Shape};
use glam::I64Vec2;

mod landform;

const CORNERS: [I64Vec2; 4] = [I64Vec2::ZERO, I64Vec2::X, I64Vec2::ONE, I64Vec2::Y];

impl Terrain {
    pub(super) fn surface_at(&self, p: I64Vec2) -> (Climate, Block) {
        self.surface_piece(p, |q| self.point(q))
    }

    pub(super) fn surface_piece(
        &self,
        p: I64Vec2,
        at: impl Fn(I64Vec2) -> Point,
    ) -> (Climate, Block) {
        let nw = at(p);
        if let Some((height, top)) = beach(p) {
            return (nw.at(height), top);
        }
        let sample = |q| if q == p { nw } else { at(q) };
        if let Some(piece) = self.landform(p, nw, sample) {
            return piece;
        }
        let corners = CORNERS.map(|delta| grade(p + delta, sample));
        let high = *corners.iter().max().unwrap();
        // 4*y denotes the top of a full cube at y. Round toward the sky
        // even below sea level. Fit a two-layer face before falling back to
        // a sheer cliff for a change that no single slope can represent.
        let y = (high + 3).div_euclid(4);
        let site = nw.at(y);
        let material = self.ground(p, site);
        if let Some(top) = fit(material, corners.map(|h| h - 4 * (y - 1)))
            && (!top.shape().is_steep() || p.x.abs().max((p.y - 4).abs()) >= 72)
        {
            return (site, top);
        }
        let site = nw.at(nw.elevation);
        (site, self.ground(p, site))
    }

    /// The two halves of a 2:1 incline share their orientation. Where the
    /// lower wedge enters the water, give it the local beach or riverbed.
    pub(super) fn steep_base(
        &self,
        p: I64Vec2,
        nw: Point,
        site: Climate,
        top: Block,
    ) -> Option<Block> {
        use Shape::*;
        let low = match top.shape() {
            SteepHighRamp => SteepLowRamp,
            SteepHighInner => SteepLowInner,
            SteepHighOuter => SteepLowOuter,
            _ => return None,
        };
        let material = if site.elevation == WATER_LEVEL + 1 {
            self.ground(p, nw.at(WATER_LEVEL))
        } else {
            top.material()
        };
        material
            .with_shape(low)?
            .with_orientation(top.orientation())
    }
}

/// All slope families list the ramp, inner and outer variants in order.
/// Use the ordinary wedge to determine the facing and type of corner.
fn slope(material: Block, mask: [u8; 4], family: Shape) -> Option<Block> {
    let wedge = Block::from_heights(material, mask)?;
    match wedge.shape() {
        Shape::Ramp | Shape::Inner | Shape::Outer => {
            wedge.with_shape(Shape::ALL[family as usize + wedge.shape() as usize - 1])
        }
        _ => None,
    }
}

fn fit(material: Block, heights: [i64; 4]) -> Option<Block> {
    use Shape::*;
    let low = *heights.iter().min()?;
    let high = *heights.iter().max()?;
    let family = match (low, high) {
        (4, 4) => return Some(material),
        (3, 3) => return material.with_shape(ThreeQuarterSlab),
        (2, 2) => return material.with_shape(HalfSlab),
        (1, 1) => return material.with_shape(QuarterSlab),
        (0, 1) => QuarterRamp1,
        (1, 2) => QuarterRamp2,
        (2, 3) => QuarterRamp3,
        (3, 4) => QuarterRamp4,
        (0, 2) => LowRamp,
        (2, 4) => HighRamp,
        (0, 4) => Ramp,
        (-4, 4) => SteepHighRamp,
        _ => return None,
    };
    if heights.iter().any(|&v| v != low && v != high) {
        return None;
    }
    slope(material, heights.map(|v| u8::from(v == high)), family)
}

/// Interpolate the even vertices first, then split each two-cell span.
/// A one-block rise over four cells becomes ¼, ½, ¾ and 1. The midpoint
/// of an edge only depends on its ends, even at a biome or chunk seam.
fn grade(p: I64Vec2, at: impl Fn(I64Vec2) -> Point) -> i64 {
    let even = |q: I64Vec2| {
        let center = at(q);
        let raw = 4 * center.elevation;
        if !center.wide {
            return raw;
        }
        let odd = q & I64Vec2::splat(2);
        midpoint(q, odd, |v| 4 * at(v).elevation, 4).unwrap_or(raw)
    };
    let odd = p & I64Vec2::ONE;
    if odd == I64Vec2::ZERO {
        return even(p);
    }
    let center = at(p);
    let raw = 4 * center.elevation;
    if !center.gentle && !center.wide {
        return raw;
    }
    midpoint(p, odd, even, 8).unwrap_or(raw)
}

fn midpoint(
    p: I64Vec2,
    offset: I64Vec2,
    height: impl Fn(I64Vec2) -> i64,
    limit: i64,
) -> Option<i64> {
    if offset == I64Vec2::ZERO {
        return None;
    }
    let a = height(p - offset);
    let b = height(p + offset);
    let (mut low, mut high) = (a.min(b), a.max(b));
    if offset.x != 0 && offset.y != 0 {
        let cross = I64Vec2::new(offset.x, -offset.y);
        let c = height(p + cross);
        let d = height(p - cross);
        low = low.min(c).min(d);
        high = high.max(c).max(d);
    }
    (high - low <= limit).then_some((low + high) / 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Biome, SIDE, Shape, World, chunk_of, player::Player};
    use glam::{I64Vec3, Vec3Swizzles, i64vec2, i64vec3};

    #[test]
    fn four_two_and_one_cell_grades_fit_every_corner_pattern() {
        let t = Terrain(42);
        let anchor = i64vec2(-(1 << 56), 1 << 55);
        let original = t.point(anchor);
        // Crossing zero in Y exercises rounding for submerged ground.
        for base in [-3, -1, 0, 7] {
            for (width, rise) in [(4, 1), (2, 1), (2, 2)] {
                for mask in 1..15 {
                    let at = |p: I64Vec2| {
                        let mut point = original;
                        point.gentle = true;
                        point.wide = width == 4;
                        point.elevation = base;
                        if let Some(i) = CORNERS.iter().position(|&q| q * width == p - anchor)
                            && mask & (1 << i) != 0
                        {
                            point.elevation += rise;
                        }
                        point
                    };
                    for i in 0..width * width {
                        let p = anchor + i64vec2(i % width, i / width);
                        let (site, block) = t.surface_piece(p, at);
                        assert_eq!(block.shape().is_quarter(), width == 4);
                        assert_eq!(block.shape().is_shallow(), width == 2 && rise == 1);
                        assert_ne!(block.shape(), Shape::Cube);
                        assert!(!block.inverted());
                        for (corner, height) in
                            CORNERS.into_iter().zip(block.bounds_at_corners()[1])
                        {
                            let expected = grade(p + corner, at);
                            assert_eq!(4 * (site.elevation - 1) + (4. * height) as i64, expected);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_ten_biomes_generate_every_shape_in_the_loaded_ground() {
        let terrain = Terrain(42);
        // Representative seed 42 columns in registry order. Check actual
        // terrain after trees, plants, water and subsoil have been written.
        let columns: [&[(i64, i64)]; 10] = [
            &[(11, 16), (-8, 1), (-4, -10), (-7, 1), (-8, 2)], // Meadows
            &[(10, -27), (-3, -19), (9, 18), (7, 17)],         // AutumnForest
            &[(22, -31), (17, -28), (-10, 3), (0, -11), (-2, -10)], // PineForest
            &[
                (-11, -15),
                (28, -6),
                (-9, -7),
                (-14, -16),
                (-15, -14),
                (-6, -7),
            ], // Desert
            &[(12, 11), (6, -7), (29, -31), (-4, -8), (-1, -5), (2, -5)], // Savanna
            &[(22, -4), (-26, 10), (13, 2), (8, -1)],          // Mountains
            &[(26, 17), (-16, 1), (27, 22), (-17, -3)],        // Snowlands
            &[(-12, -20), (-19, 19), (-2, 17), (-3, 9)],       // Wetlands
            &[
                (12, -14),
                (-26, 25),
                (-1, 10),
                (5, 18),
                (4, 17),
                (13, -14),
                (-5, 6),
                (4, 26),
            ], // TropicalForest
            &[(-11, 5), (7, -30), (10, -29), (8, -30)],        // Coast
        ];
        for (biome, sites) in Biome::ALL.into_iter().zip(columns) {
            let mut seen = [false; Shape::ALL.len()];
            let mut world = World::seeded(42);
            for &(cx, cz) in sites {
                let column = i64vec2(cx, cz);
                world.load_column(column);
                for i in 0..SIDE * SIDE {
                    let p = column * SIDE + i64vec2(i % SIDE, i / SIDE);
                    let (site, original) = terrain.surface_at(p);
                    if site.biome != biome {
                        continue;
                    }
                    let at = i64vec3(p.x, site.elevation, p.y);
                    let top = world.get(at);
                    if top != original {
                        // A trunk or outcrop can replace a slope.
                        assert_eq!(top.shape(), Shape::Cube);
                        assert!(!original.shape().is_steep());
                        continue;
                    }
                    assert_eq!(top.material(), terrain.ground(p, site));
                    assert!(!top.inverted());
                    seen[top.shape() as usize] = true;
                    if top.shape().is_steep() {
                        let low = world.get(at - I64Vec3::Y);
                        assert_eq!(low.shape() as usize + 3, top.shape() as usize);
                        assert_eq!(low.orientation(), top.orientation());
                        if at.y == WATER_LEVEL + 1 {
                            assert!(matches!(low.material(), Block::SAND | Block::MUD));
                        }
                        seen[low.shape() as usize] = true;
                    }
                }
            }
            for shape in Shape::ALL {
                assert!(seen[shape as usize], "{biome:?} lacks {shape:?}");
            }
        }
    }

    #[test]
    fn walk_up_and_down_two_and_four_cell_snow_banks_without_jumping() {
        let mut world = World::seeded(42);
        for (base, run, ticks) in [
            (i64vec3(-234, 8, 63), 2., 13),
            (i64vec3(-476, 12, -97), 4., 40),
        ] {
            world.load_column(chunk_of(base).xz());
            let mut player = Player::standing_on(&world, base);
            let start = player.feet.relative_to(base);
            for dir in [glam::Vec3::X, glam::Vec3::NEG_X] {
                for _ in 0..ticks {
                    player.step(&world, dir, false, false, 1. / 60.);
                    assert!(player.grounded);
                }
                let here = player.feet.relative_to(base);
                if dir.x > 0. {
                    assert!(here.x > run - 1.);
                    assert!((here.y - start.y - (here.x - start.x) / run).abs() < 0.001);
                } else {
                    assert!(here.distance(start) < 0.001);
                }
            }
        }
    }

    #[test]
    fn sloping_edges_and_mined_ground_survive_opposite_load_orders() {
        for (a, across, uphill, run) in [
            (i64vec3(-234, 8, 63), I64Vec3::Z, I64Vec3::X, 2),
            (i64vec3(-513, 7, 20), I64Vec3::X, I64Vec3::Z, 2),
            (i64vec3(-476, 12, -97), I64Vec3::Z, I64Vec3::X, 4),
            (i64vec3(-497, 8, -152), I64Vec3::X, I64Vec3::Z, 4),
        ] {
            let b = a + across;
            let (left, right) = (chunk_of(a).xz(), chunk_of(b).xz());
            assert_ne!(left, right);
            let mut w = World::seeded(42);
            w.load_column(left);
            w.load_column(right);
            for i in 0..run {
                let p = a + uphill * i;
                let low = i as f32 / run as f32;
                let (near, far) = (w.get(p), w.get(p + across));
                assert_eq!(near.shape(), far.shape());
                assert_eq!(near.shape().is_quarter(), run == 4);
                assert_eq!(near.shape().is_shallow(), run == 2);
                let edge = near.edge_bounds(across.as_ivec3())[1];
                let [r, l] = far.edge_bounds(-across.as_ivec3())[1];
                assert_eq!(edge, [l, r]);
                assert_eq!([l.min(r), l.max(r)], [low, low + 1. / run as f32]);
            }
            let keep = w.get(b);
            w.set_edit(a, Block::AIR);
            w.unload_column(left);
            w.unload_column(right);
            w.load_column(right);
            w.load_column(left);
            assert_eq!(w.get(a), Block::AIR);
            assert_eq!(w.get(b), keep);
        }
    }
}
