//! Terrain corners are shared world coordinates. Work in half blocks until
//! selecting the final piece so a gentle rise can cross a chunk boundary.
use super::{Climate, Terrain, beach, climate::Point};
use crate::Block;
use glam::I64Vec2;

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
        let corners = CORNERS.map(|delta| grade(p + delta, |s| if s == p { nw } else { at(s) }));
        let high = *corners.iter().max().unwrap();
        // A lattice value of 2*y denotes the top of a cube at y. Round
        // up to keep the lower half of a ramp in the same layer as its top.
        let y = (high + 1).div_euclid(2);
        if corners.iter().all(|&h| h >= 2 * y - 2) {
            let site = nw.at(y);
            let material = self.ground(p, site);
            let heights = corners.map(|h| (h - 2 * y + 2) as u8);
            let piece = if heights.contains(&1) {
                Block::from_shallow(material, heights, false)
            } else {
                Block::from_heights(material, heights.map(|h| h / 2))
            };
            if let Some(top) = piece {
                return (site, top);
            }
        }
        // A cliff, saddle or change of grade that no single wedge can
        // represent stays solid at the original terrain height.
        let site = nw.at(nw.elevation);
        (site, self.ground(p, site))
    }
}

/// A two-cell patch has four integer anchors. Interpolate each edge from
/// its two anchors alone, then put the center halfway up the relief. This
/// splits a one-block rise into matching low and high ramps or corners.
/// A two-block rise produces 45° pieces. Keep the original samples in
/// the spawn valley and on cliffs too steep to span in two blocks.
fn grade(p: I64Vec2, at: impl Fn(I64Vec2) -> Point) -> i64 {
    let center = at(p);
    let odd = p & I64Vec2::ONE;
    if odd == I64Vec2::ZERO || !center.gentle {
        return 2 * center.elevation;
    }
    let height = |q| at(q).elevation;
    let a = height(p - odd);
    let b = height(p + odd);
    let (mut low, mut high) = (a.min(b), a.max(b));
    if odd == I64Vec2::ONE {
        let cross = I64Vec2::new(1, -1);
        let c = height(p + cross);
        let d = height(p - cross);
        low = low.min(c).min(d);
        high = high.max(c).max(d);
    }
    if high - low <= 2 {
        low + high
    } else {
        2 * center.elevation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Biome, SIDE, Shape, World, chunk_of, player::Player};
    use glam::{I64Vec3, Vec3Swizzles, i64vec2, i64vec3};

    #[test]
    fn gentle_and_steep_grades_fit_every_corner_pattern() {
        let t = Terrain(42);
        // Crossing zero in Y exercises rounding for submerged ground.
        for base in [-3, -1, 0, 7] {
            for rise in [1, 2] {
                for mask in 1..15 {
                    let anchor = i64vec2(-(1 << 56), 1 << 55);
                    let at = |p: I64Vec2| {
                        let d = p - anchor;
                        let mut point = t.point(anchor);
                        point.gentle = true;
                        point.elevation = base;
                        if let Some(i) = CORNERS.iter().position(|&q| q * 2 == d)
                            && mask & (1 << i) != 0
                        {
                            point.elevation += rise;
                        }
                        point
                    };
                    for d in CORNERS {
                        let p = anchor + d;
                        let (site, block) = t.surface_piece(p, at);
                        assert_eq!(block.shape().is_shallow(), rise == 1);
                        assert_ne!(block.shape(), Shape::Cube);
                        assert!(!block.inverted());
                        let tops = block.bounds_at_corners()[1];
                        for (corner, height) in CORNERS.into_iter().zip(tops) {
                            let expected = grade(p + corner, at);
                            assert_eq!(2 * (site.elevation - 1) + (2. * height) as i64, expected);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_ten_biomes_generate_lower_and_upper_ramps_and_corners() {
        let t = Terrain(42);
        let mut world = World::seeded(42);
        // One naturally sloping column from each biome in registry order.
        let columns = [
            (-23, -23),
            (-28, 21),
            (-28, -6),
            (-20, -16),
            (-28, 22),
            (-27, -16),
            (-28, -7),
            (-28, 3),
            (-26, 24),
            (-28, 25),
        ];
        for (biome, (x, z)) in Biome::ALL.into_iter().zip(columns) {
            let column = i64vec2(x, z);
            world.load_column(column);
            let mut seen = [false; Shape::ALL.len()];
            for z in 0..SIDE {
                for x in 0..SIDE {
                    let p = column * SIDE + i64vec2(x, z);
                    let (site, original) = t.surface_at(p);
                    if site.biome != biome || !original.shape().is_shallow() {
                        continue;
                    }
                    let b = world.get(i64vec3(p.x, site.elevation, p.y));
                    if b.shape() == Shape::Cube {
                        continue; // A tree or outcrop may replace the slope.
                    }
                    assert_eq!(b, original);
                    assert_eq!(b.material(), t.ground(p, site));
                    assert!(!b.inverted());
                    seen[b.shape() as usize] = true;
                }
            }
            for shape in Shape::ALL.into_iter().filter(|s| s.is_shallow()) {
                assert!(seen[shape as usize], "{biome:?} lacks {shape:?}");
            }
        }
    }

    #[test]
    fn walk_up_and_down_a_generated_snow_bank_without_jumping() {
        let mut world = World::seeded(42);
        let base = i64vec3(-448, 15, -97);
        world.load_column(chunk_of(base).xz());
        let mut player = Player::standing_on(&world, base);
        let start = player.feet.relative_to(base);
        for dir in [glam::Vec3::X, glam::Vec3::NEG_X] {
            for _ in 0..13 {
                player.step(&world, dir, false, false, 1. / 60.);
                assert!(player.grounded);
            }
            let here = player.feet.relative_to(base);
            if dir.x > 0. {
                assert!(here.x > 1. && here.y > start.y + 0.25);
            } else {
                assert!(here.distance(start) < 0.001);
            }
        }
    }

    #[test]
    fn sloping_edges_and_mined_ground_survive_opposite_load_orders() {
        for (a, across, uphill) in [
            (i64vec3(-448, 15, -97), I64Vec3::Z, I64Vec3::X),
            (i64vec3(-433, 6, 40), I64Vec3::X, I64Vec3::Z),
        ] {
            let b = a + across;
            let (left, right) = (chunk_of(a).xz(), chunk_of(b).xz());
            assert_ne!(left, right);
            let mut w = World::seeded(42);
            w.load_column(left);
            w.load_column(right);
            for (p, low) in [(a, 0.), (a + uphill, 0.5)] {
                let (near, far) = (w.get(p), w.get(p + across));
                assert!(near.shape().is_shallow() && far.shape().is_shallow());
                let edge = near.edge_bounds(across.as_ivec3())[1];
                let [r, l] = far.edge_bounds(-across.as_ivec3())[1];
                assert_eq!(edge, [l, r]);
                assert_eq!([l.min(r), l.max(r)], [low, low + 0.5]);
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
