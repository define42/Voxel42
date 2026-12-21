//! Mesh the free surface and exposed sides of a water volume. A ramp and
//! the water over it occupy different parts of the same cell.
use super::{NORMALS, Neighbors, Vertex};
use crate::lighting::{Light, LightMap};
use glam::{IVec3, Vec2, Vec3, vec2, vec3};
use voxel42_world::{Block, Shape};

impl Neighbors<'_> {
    fn level(&self, cell: IVec3, b: Block) -> f32 {
        b.water_fill(self.sea_y.map(|y| y - i64::from(cell.y)), |d| {
            self.get(cell + d)
        })
    }

    /// Also tell the grass mesher when a sloping bank is flooded.
    pub(super) fn liquid(
        &self,
        vertices: &mut Vec<Vertex>,
        lights: &LightMap,
        cell: IVec3,
        b: Block,
    ) -> bool {
        let height = self.level(cell, b);
        if height == 0. {
            return false;
        }
        // A solid cell has no propagated skylight. Use the open space
        // above the bed for the water lying on its sloping face.
        let mut water = Water {
            vertices,
            cell: cell.as_vec3(),
            block: b,
            height,
            light: lights.get(if b.is_water() { cell } else { cell + IVec3::Y }),
            banks: 0,
        };
        for (bit, face) in [1, 0, 5, 4].into_iter().enumerate() {
            let d = NORMALS[face];
            let neighbor = self.get(cell + d);
            if neighbor.is_solid() && neighbor.edge_min_height(-d) >= height {
                water.banks |= 1 << bit;
                if !neighbor.inverted() {
                    continue;
                }
            }
            let bottom = self.level(cell + d, neighbor);
            if bottom < height {
                water.side(face, bottom, neighbor);
            }
        }
        let above = self.get(cell + IVec3::Y);
        if !above.is_water() && !(height == 1. && above.is_solid() && !above.inverted()) {
            water.surface();
        }
        // Water above an upright slope continues down to the actual bed.
        // Never draw the flat underside of the upper cell inside that water.
        let below = self.get(cell - IVec3::Y);
        if b.is_water() && !below.is_water() && !below.is_solid() {
            water.quad(3, [Vec3::ZERO, Vec3::X, Vec3::X + Vec3::Z, Vec3::Z]);
        }
        true
    }
}

struct Water<'a> {
    vertices: &'a mut Vec<Vertex>,
    cell: Vec3,
    block: Block,
    height: f32,
    light: Light,
    banks: i16,
}

impl Water<'_> {
    fn quad(&mut self, face: usize, corners: [Vec3; 4]) {
        let liquid = self.block.is_water();
        let state = if liquid { self.block.state() } else { 0 };
        for offset in corners {
            let mut v = Vertex::new(self.cell + offset, [0, 0, face as i8, -4], self.light.rgb());
            v.set_visibility([self.light.sky(), state]);
            v.grain = [self.banks, i16::from(!liquid)];
            // Only a vertex exactly on the next grid plane belongs to
            // the high corner. Clipped positions may be fractional.
            v.light[3] = u8::from(offset.x == 1.)
                | (u8::from(offset.y == 1.) << 1)
                | (u8::from(offset.z == 1.) << 2);
            self.vertices.push(v);
        }
    }

    fn surface(&mut self) {
        let h = self.height;
        let b = self.block;
        if b.shape().subdivisions() > 1 {
            // Clip each *actual* surface triangle. A curved channel can have
            // four high corners and still be completely open in the middle.
            b.for_each_triangle(b.shape().subdivisions(), |triangle| {
                // Snap round-off at the waterline before clipping to avoid slivers.
                let triangle = triangle.map(|p| {
                    if (p.y - h).abs() <= f32::EPSILON {
                        p.with_y(h)
                    } else {
                        p
                    }
                });
                if triangle.iter().all(|p| p.y >= h) {
                    return;
                }
                let mut out = [Vec3::ZERO; 4];
                let mut len = 0;
                let mut prev = triangle[2];
                for p in triangle {
                    if (prev.y - h) * (p.y - h) < 0. {
                        out[len] = prev.lerp(p, (h - prev.y) / (p.y - prev.y)).with_y(h);
                        len += 1;
                    }
                    if p.y <= h {
                        out[len] = p.with_y(h);
                        len += 1;
                    }
                    prev = p;
                }
                if len == 3 {
                    out[3] = out[2];
                }
                self.quad(2, out);
            });
            return;
        }
        let mut rect = |x0, z0, x1, z1| {
            let corners =
                [(x0, z1), (x1, z1), (x1, z0), (x0, z0)].map(|(x, z)| match b.orientation() / 4 {
                    0 => vec3(x, h, z),
                    1 => vec3(1. - z, h, x),
                    2 => vec3(1. - x, h, 1. - z),
                    _ => vec3(z, h, 1. - x),
                });
            self.quad(2, corners);
        };
        if b.is_water() {
            rect(0., 0., 1., 1.);
            return;
        }
        // In the unrotated cell the ramp rises northward and the other
        // fold rises eastward. Inner corners use max, outer corners min.
        // Intersect those two planes with the horizontal waterline.
        let bed = b.bounds_at_corners()[1];
        let lo = bed.into_iter().fold(1., f32::min);
        let hi = bed.into_iter().fold(0., f32::max);
        if h <= lo {
            return;
        }
        if h >= hi {
            rect(0., 0., 1., 1.);
        } else {
            let t = (h - lo) / (hi - lo);
            match b.shape().profile() {
                Shape::Ramp => rect(0., 1. - t, 1., 1.),
                Shape::Inner => rect(0., 1. - t, t, 1.),
                Shape::Outer => {
                    rect(0., 0., t, 1.);
                    rect(t, 1. - t, 1., 1.);
                }
                _ => unreachable!(),
            }
        }
    }

    fn side(&mut self, face: usize, bottom: f32, neighbor: Block) {
        let d = NORMALS[face];
        let n = d.as_vec3();
        let u = Vec3::Y.cross(n);
        let at = |v: Vec2| (Vec3::ONE + n + u * (2. * v.x - 1.)).with_y(0.) * 0.5 + Vec3::Y * v.y;
        let steps = self
            .block
            .shape()
            .subdivisions()
            .max(neighbor.shape().subdivisions());
        for i in 0..steps {
            let tx = |x: f32| (i as f32 + x) / steps as f32;
            let mut edge = Side::strip(bottom, self.height);
            if !self.block.is_water() {
                edge.clip([0., 1.].map(|x| self.block.edge_at(d, tx(x))[1]), false);
            }
            if neighbor.is_solid() {
                let ceiling = neighbor.inverted();
                let limit =
                    [0., 1.].map(|x| neighbor.edge_at(-d, 1. - tx(x))[usize::from(!ceiling)]);
                edge.clip(limit, ceiling);
            }
            // Clipping a rectangle against two linear edges leaves at most
            // six corners. Pair triangles in a fan for the shared quad buffer.
            for k in (1..edge.len.saturating_sub(1)).step_by(2) {
                self.quad(
                    face,
                    [0, k, k + 1, (k + 2).min(edge.len - 1)].map(|j| {
                        let p = edge.points[j];
                        at(vec2(tx(p.x), p.y))
                    }),
                );
            }
        }
    }
}

struct Side {
    points: [Vec2; 6],
    len: usize,
}

impl Side {
    fn strip(lo: f32, hi: f32) -> Self {
        Self {
            points: [
                vec2(0., lo),
                vec2(1., lo),
                vec2(1., hi),
                vec2(0., hi),
                Vec2::ZERO,
                Vec2::ZERO,
            ],
            len: 4,
        }
    }

    // Clip an exposed side against the rising bed or an inverted overhang.
    fn clip(&mut self, [a, b]: [f32; 2], ceiling: bool) {
        if self.len == 0 {
            return;
        }
        let distance = |p: Vec2| {
            let dy = p.y - (a + (b - a) * p.x);
            if ceiling { -dy } else { dy }
        };
        let old = self.points;
        let mut prev = old[self.len - 1];
        let mut n = 0;
        for &p in &old[..self.len] {
            let (u, v) = (distance(prev), distance(p));
            if u * v < 0. {
                self.points[n] = prev.lerp(p, u / (u - v));
                n += 1;
            }
            if v >= 0. {
                self.points[n] = p;
                n += 1;
            }
            prev = p;
        }
        self.len = n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lighting::Light, mesh::build_chunk};
    use glam::{I64Vec3, i64vec3};
    use voxel42_world::{SIDE, WATER_LEVEL, World};

    #[test]
    fn only_exposed_water_faces_cross_a_chunk_border() {
        let lights = LightMap::uniform(Light::SKY);
        let mut w = World::default();
        let p = i64vec3(SIDE - 1, SIDE - 1, 0);
        w.set(p, Block::WATER);
        w.set(p + I64Vec3::X, Block::WATER);
        w.set(p + I64Vec3::Y, Block::SPRING);
        w.set(p - I64Vec3::Y, Block::STONE);
        let (solid, _, water) = build_chunk(&w, I64Vec3::ZERO, &lights);
        assert_eq!(solid.len(), 24, "the submerged bed must remain visible");
        assert_eq!(water.len(), 16);
        let strip: Vec<_> = water.iter().filter(|v| v.material[2] == 0).collect();
        assert_eq!(strip.len(), 4);
        assert!(
            strip
                .iter()
                .all(|v| v.position[1] >= 15. + Block::WATER.water_height())
        );
        assert!(
            water
                .iter()
                .all(|v| v.material[2] != 2 && v.material[2] != 3)
        );
        w.set(p + I64Vec3::Y, Block::AIR);
        let (_, _, water) = build_chunk(&w, I64Vec3::ZERO, &lights);
        assert_eq!(water.len(), 16);
        assert!(water.iter().all(|v| v.material[2] != 0));
        assert!(water.iter().all(|v| v.visibility() == [15, 0]));
        let neighbor = build_chunk(&w, I64Vec3::X, &lights).2;
        assert_eq!(neighbor.len(), 20);
        assert!(neighbor.iter().all(|v| v.material[2] != 1));
    }

    #[test]
    fn wet_surface_covers_exactly_the_low_part_of_each_slope() {
        let lights = LightMap::uniform(Light::SKY);
        for shape in Shape::ALL.into_iter().skip(1) {
            for turn in [0, 4, 8, 12] {
                let bed = Block::shaped(Block::SAND.id(), 0, turn, shape).unwrap();
                for state in [0, 2, 5, 8] {
                    let source = Block::new(Block::WATER.id(), state, 0).unwrap();
                    let mut w = World::default();
                    w.set(I64Vec3::ZERO, bed);
                    // Supply every open side, including a channel that
                    // is dry at both ends of a horizontal edge.
                    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                        w.set(d.as_i64vec3(), source);
                    }
                    let h = w.water_height(I64Vec3::ZERO);
                    let neighbors = Neighbors::new(&w, I64Vec3::ZERO);
                    let mut vertices = Vec::new();
                    neighbors.liquid(&mut vertices, &lights, IVec3::ZERO, bed);
                    let mut area = 0.;
                    for quad in vertices.as_chunks::<4>().0 {
                        let [a, b, c, d] = quad.map(|v| Vec3::from_array(v.position));
                        let normal = quad[0].material[2];
                        if normal == 2 {
                            let size = (b - a).cross(c - a).y * 0.5 + (c - a).cross(d - a).y * 0.5;
                            assert!(
                                size > 0.,
                                "{shape:?} turn {turn} state {state} {a:?} {b:?} {c:?} {d:?}"
                            );
                            area += size;
                        }
                        for v in quad {
                            let [x, y, z] = v.position;
                            assert!(y >= bed.surface_height(x, z) - 1e-6 && y <= h + 1e-6);
                            assert_eq!(v.grain[1], 1, "the sand owns the selection");
                            if normal == 2 {
                                assert_eq!(y, h);
                            }
                        }
                    }
                    // Every possible flow height is an exact multiple of 1/64.
                    // Midpoint samples count the area without repeating the
                    // mesher's shape or orientation calculations.
                    let mut wet = 0;
                    for z in 0..64 {
                        for x in 0..64 {
                            let at = |i| (i as f32 + 0.5) / 64.;
                            wet += u32::from(bed.surface_height(at(x), at(z)) < h);
                        }
                    }
                    let error = (area - wet as f32 / 4096.).abs();
                    // The older straight grades meet the sampling grid
                    // exactly. Curved and double rises can intersect a bin.
                    let tolerance = if shape.subdivisions() == 1 { 0. } else { 0.018 };
                    assert!(
                        error <= tolerance,
                        "{shape:?} turn {turn} state {state} area={area} wet={wet}"
                    );
                }
            }
        }
    }

    #[test]
    fn shallow_coast_and_marsh_join_across_a_seam_without_a_water_cell() {
        let mut world = World::seeded(42);
        let low = i64vec3(SIDE - 1, WATER_LEVEL, 0);
        let high = low + I64Vec3::X;
        // The bed climbs east from 0 through 1/2 to 1. The waterline
        // crosses the upper piece three quarters of the way along it.
        world.set(
            low,
            Block::from_shallow(Block::SAND, [0, 1, 1, 0], false).unwrap(),
        );
        world.set(
            high,
            Block::from_shallow(Block::MUD, [1, 2, 2, 1], false).unwrap(),
        );
        let seam = SIDE as f32;
        for (p, side, xs) in [(low, 0, [seam - 1., seam]), (high, 1, [0., 0.75])] {
            let key = voxel42_world::chunk_of(p);
            let lights = LightMap::build(&world, key);
            let water = build_chunk(&world, key, &lights).2;
            assert_eq!(world.water_height(p), 0.875);
            assert!(water.iter().all(|v| v.material[2] != side));
            let top: Vec<_> = water.iter().filter(|v| v.material[2] == 2).collect();
            assert_eq!(top.len(), 4);
            for x in xs {
                assert_eq!(top.iter().filter(|v| v.position[0] == x).count(), 2);
            }
            for v in top {
                assert_eq!(v.position[1], WATER_LEVEL as f32 + 0.875);
                assert_eq!(v.visibility()[0], 15);
                assert_eq!(v.grain[0], 0, "foam on seam");
            }
        }
    }

    #[test]
    fn seed_42_beach_has_no_water_wall_or_foam_at_the_grid_line() {
        let mut world = World::seeded(42);
        let p = i64vec3(2, 3, -447);
        let key = voxel42_world::chunk_of(p);
        world.load_column(glam::i64vec2(key.x, key.z));
        let local = (p - key * SIDE).as_ivec3();
        assert_eq!(world.get(p), Block::WATER);
        let lights = LightMap::build(&world, key);
        let neighbors = Neighbors::new(&world, key);
        let mut faces = Vec::new();
        neighbors.liquid(&mut faces, &lights, local, Block::WATER);
        assert!(faces.iter().all(|v| v.material[2] != 4));
        let top = faces.iter().find(|v| v.material[2] == 2).unwrap();
        assert_eq!(top.grain[0] & 8, 0);
        // The beach rises half a block per cell. The lower ramp is fully
        // wet and the upper one reaches the waterline at Z = 2.75.
        for (dz, shape, end) in [(1, Shape::LowRamp, 2.), (2, Shape::HighRamp, 2.75)] {
            let bed = world.get(p + dz * I64Vec3::Z);
            assert_eq!(bed.material(), Block::SAND);
            assert_eq!(bed.shape(), shape);
            faces.clear();
            neighbors.liquid(&mut faces, &lights, local + dz as i32 * IVec3::Z, bed);
            assert!(faces.iter().all(|v| v.material[2] != 5));
            let surface: Vec<_> = faces.iter().filter(|v| v.material[2] == 2).collect();
            assert_eq!(surface.len(), 4);
            for v in surface {
                let point = Vec3::from_array(v.position) - local.as_vec3();
                assert_eq!(point.y, 0.875);
                assert!(point.z == dz as f32 || point.z == end);
                assert_eq!(v.visibility()[0], 15);
                assert_eq!(v.grain[0] & 4, 0);
            }
        }
    }

    #[test]
    fn water_follows_a_two_cell_bank_across_a_vertical_chunk_boundary() {
        let mut world = World::default();
        let lights = LightMap::uniform(Light::SKY);
        world.set(
            I64Vec3::NEG_Y,
            Block::SAND.with_shape(Shape::SteepLowRamp).unwrap(),
        );
        world.set(
            I64Vec3::ZERO,
            Block::SAND.with_shape(Shape::SteepHighRamp).unwrap(),
        );
        for source in [I64Vec3::Y, I64Vec3::Z] {
            world.set(source, Block::WATER);
            assert_eq!(world.water_height(I64Vec3::NEG_Y), 1.);
            let (_, _, water) = build_chunk(&world, I64Vec3::NEG_Y, &lights);
            assert!(water.iter().all(|v| !matches!(v.material[2], 2 | 3)));
            // The open south edge is wet from the low foot to the seam.
            for y in [SIDE - 1, SIDE] {
                assert!(
                    water
                        .iter()
                        .any(|v| v.material[2] == 4 && v.position[1] == y as f32)
                );
            }
            world.set(source, Block::AIR);
            assert!(build_chunk(&world, I64Vec3::NEG_Y, &lights).2.is_empty());
        }
    }

    #[test]
    fn water_on_a_slope_below_a_chunk_seam_has_no_internal_floor() {
        let mut world = World::default();
        let lights = LightMap::uniform(Light::SKY);
        let bed = Block::SAND.with_shape(Shape::Ramp).unwrap();
        world.set(I64Vec3::NEG_Y, bed);
        world.set(I64Vec3::ZERO, Block::WATER);
        let (_, _, above) = build_chunk(&world, I64Vec3::ZERO, &lights);
        assert!(above.iter().all(|v| v.material[2] != 3));
        let (_, _, below) = build_chunk(&world, I64Vec3::NEG_Y, &lights);
        assert!(!below.is_empty());
        assert!(below.iter().all(|v| !matches!(v.material[2], 2 | 3)));
        world.set(I64Vec3::ZERO, Block::AIR);
        assert!(build_chunk(&world, I64Vec3::NEG_Y, &lights).2.is_empty());
    }
}
