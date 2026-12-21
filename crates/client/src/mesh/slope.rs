//! Partial faces use the existing shared quad index buffer. Repeating the
//! last vertex of a triangle makes the second indexed triangle degenerate.
use super::{Vertex, face_light};
use glam::{IVec3, Vec3};
use voxel42_world::{Block, Shape};

/// Heights along the left and right ends of a vertical face seen from outside.
fn edge(block: Block, normal: IVec3) -> [u8; 2] {
    let [nw, ne, se, sw] = block.heights();
    match normal {
        IVec3::NEG_Z => [ne, nw],
        IVec3::X => [se, ne],
        IVec3::Z => [sw, se],
        IVec3::NEG_X => [nw, sw],
        _ => unreachable!(),
    }
}

pub(super) enum Side {
    Hidden,
    Full,
    // At one end the whole block height is visible. The opposite point
    // can be at height 0, 1/2 (crossing ramps), or 1, in half-block units.
    Triangle { left: bool, tip: u8 },
}

impl Side {
    pub(super) fn between(block: Block, other: Block, normal: IVec3) -> Self {
        let [a, b] = edge(block, normal);
        let [d, c] = edge(other, -normal);
        match (a > c, b > d) {
            (false, false) => Self::Hidden,
            (true, true) => Self::Full,
            (true, false) => Self::Triangle {
                left: true,
                tip: b + d,
            },
            (false, true) => Self::Triangle {
                left: false,
                tip: a + c,
            },
        }
    }

    pub(super) fn clip(self, quad: &mut [Vertex; 4], grass: bool) {
        let Self::Triangle { left, tip } = self else {
            return;
        };
        let [a, b, c, d] = *quad;
        let mut point = match (left, tip) {
            (true, 0) => b,
            (false, 0) => a,
            (true, 2) => c,
            (false, 2) => d,
            _ => {
                let mut mid = a;
                for i in 0..3 {
                    mid.position[i] = (a.position[i] + c.position[i]) * 0.5;
                    mid.light[i] = a.light[i].midpoint(c.light[i]);
                }
                mid.material[..2].copy_from_slice(&[1, 1]);
                mid.light[3] &= c.light[3];
                mid
            }
        };
        // The turf fringe follows the slope instead of a horizontal band.
        if grass {
            point.material[1] = 0;
        }
        *quad = if left {
            [a, point, d, d]
        } else {
            [point, b, c, c]
        };
        for (i, vertex) in quad.iter_mut().enumerate() {
            // Barycentric corner IDs let the shader outline the diagonal edge.
            vertex.light[3] |= ((i + 1).min(3) as u8) << 4;
        }
    }
}

/// Tilt the top quad. Folding along the diagonal with unequal heights
/// produces the two intersecting planes of an inside or outside corner.
pub(super) fn top(vertices: &mut Vec<Vertex>, block: Block, mut quad: [Vertex; 4], sunlit: bool) {
    // The top face starts at SW and runs toward SE, NE, NW.
    let [nw, ne, se, sw] = block.heights();
    for (v, h) in quad.iter_mut().zip([sw, se, ne, nw]) {
        v.position[1] -= f32::from(1 - h);
        if h == 0 {
            v.light[3] &= !2;
        }
    }
    let mut emit = |mut face: [Vertex; 4]| {
        if sunlit {
            let [a, b, c, _] = face.map(|v| Vec3::from_array(v.position));
            let outward = (b - a).cross(c - a).as_ivec3().with_y(0);
            let tint = (Vec3::ONE + face_light(outward) / face_light(IVec3::Y)) * 0.5;
            for v in &mut face {
                for (channel, factor) in v.light.iter_mut().zip(tint.to_array()) {
                    *channel = (f32::from(*channel) * factor).round() as u8;
                }
            }
        }
        vertices.extend(face);
    };
    if block.shape() == Shape::Ramp {
        emit(quad);
    } else {
        if sw == ne {
            quad.rotate_left(1);
        }
        let [a, b, c, d] = quad;
        emit([a, b, c, c]);
        emit([a, c, d, d]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build;
    use glam::{I64Vec3, i64vec3};
    use voxel42_world::{SIDE, World, chunk_of};

    fn slopes() -> impl Iterator<Item = Block> {
        [Shape::Ramp, Shape::Inner, Shape::Outer]
            .into_iter()
            .flat_map(|shape| {
                let id = Block::GRASS.with_shape(shape).unwrap().id();
                [0, 4, 8, 12].map(move |rotation| Block::new(id, 31, rotation).unwrap())
            })
    }

    fn triangles(vertices: &[Vertex], cell: I64Vec3) -> impl Iterator<Item = [Vec3; 3]> {
        // Decode the same owning-cell bits as the vertex shader. This checks
        // clipped midpoints as well as vertices lowered to the bottom plane.
        let local = (cell - chunk_of(cell) * SIDE).as_vec3();
        vertices.as_chunks::<4>().0.iter().flat_map(move |quad| {
            let [a, b, c, d] = quad.map(|v| {
                let p = Vec3::from_array(v.position);
                let high = [1, 2, 4].map(|mask| f32::from(v.light[3] & mask != 0));
                assert_eq!(p.floor() - Vec3::from_array(high), local);
                p - local
            });
            [[a, b, c], [a, c, d]]
        })
    }

    #[test]
    fn slope_mesh_follows_surface_in_all_directions_without_floating_plants() {
        let p = i64vec3((1 << 60) + 1, -3, -(1 << 54) + 2);
        for block in slopes() {
            let mut world = World::default();
            world.set(p, block);
            let vertices = build(&world, chunk_of(p));
            // All grass shapes share one atlas row. Sprites
            // belong to flat turf only, so no billboard can hang off an edge.
            assert!(
                vertices
                    .iter()
                    .all(|v| v.material[3] == Block::GRASS.id() as i8)
            );
            let (mut top, mut base) = (0, 0);
            for [a, b, c] in triangles(&vertices, p) {
                let normal = (b - a).cross(c - a);
                if normal == Vec3::ZERO {
                    continue;
                }
                let center = (a + b + c) / 3.;
                let height = block.surface_height(center.x, center.z);
                if normal.y > 0. {
                    assert!((center.y - height).abs() < 1e-5);
                    assert_eq!(normal.y, 1.);
                    assert_eq!(normal.length_squared(), 2.);
                    top += 1;
                } else if normal.y < 0. {
                    assert_eq!(center.y, 0.);
                    base += 1;
                } else {
                    assert!(center.y < height);
                }
            }
            assert_eq!((top, base), (2, 2));
        }
    }

    #[test]
    fn clipped_faces_cover_only_the_exposed_area_across_chunk_seams() {
        let blocks: Vec<_> = slopes().chain([Block::STONE]).collect();
        let p = i64vec3(-1, 7, SIDE - 1);
        for axis in [I64Vec3::X, I64Vec3::Z] {
            let q = p + axis;
            let mut world = World::default();
            for &a in &blocks {
                for &b in &blocks {
                    world.set(p, a);
                    world.set(q, b);
                    for (here, there, cell, n) in [(a, b, p, axis), (b, a, q, -axis)] {
                        let normal = n.as_vec3();
                        let face = (Vec3::ONE + normal) * 0.5;
                        let vertices = build(&world, chunk_of(cell));
                        let mut area = 0.;
                        for [x, y, z] in triangles(&vertices, cell) {
                            if [x, y, z].iter().all(|v| (*v - face).dot(normal) == 0.) {
                                let projected = (y - x).cross(z - x).dot(normal);
                                assert!(projected >= 0.);
                                area += projected * 0.5;
                            }
                        }
                        // Opposing edges can only cross at the midpoint. The
                        // midpoint rule on each half integrates exactly.
                        let expected: f32 = [-0.25, 0.25]
                            .into_iter()
                            .map(|t| {
                                let s = face + Vec3::Y.cross(normal) * t;
                                let other = s - normal;
                                let difference = here.surface_height(s.x, s.z)
                                    - there.surface_height(other.x, other.z);
                                difference.max(0.) * 0.5
                            })
                            .sum();
                        assert_eq!(area, expected, "{here:?} against {there:?} at {n}");
                    }
                }
            }
        }
    }

    #[test]
    fn slopes_hide_the_floor_below_but_expose_the_ceiling_above() {
        let mut world = World::default();
        for y in [-1, 1] {
            world.set(I64Vec3::Y * y, Block::STONE);
        }
        world.set(I64Vec3::ZERO, Block::STONE.with_shape(Shape::Ramp).unwrap());
        let floor = build(&world, I64Vec3::NEG_Y);
        assert!(
            floor
                .as_chunks::<4>()
                .0
                .iter()
                .all(|q| q[0].material[2] != 0)
        );
        let top = build(&world, I64Vec3::ZERO);
        assert!(
            top.as_chunks::<4>()
                .0
                .iter()
                .any(|q| q.iter().all(|v| v.position[1] == 1.))
        );
        assert!(
            top.as_chunks::<4>()
                .0
                .iter()
                .any(|q| q[0].material[2] == 0 && q.iter().any(|v| v.position[1] == 0.))
        );
    }
}
