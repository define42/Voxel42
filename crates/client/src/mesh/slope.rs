//! Mesh the actual exposed intervals of a cell's four sides. Both the cap
//! and the collision code use the same corner heights from the world crate.
use super::{UV_SCALE, Vertex, face_light};
use glam::{IVec3, Vec3};
use voxel42_world::{Block, Shape};

/// Endpoints as seen from outside a vertical face, ordered left to right.
fn edge(block: Block, normal: IVec3) -> [[f32; 2]; 2] {
    block
        .bounds_at_corners()
        .map(|[nw, ne, se, sw]| match normal {
            IVec3::NEG_Z => [ne, nw],
            IVec3::X => [se, ne],
            IVec3::Z => [sw, se],
            IVec3::NEG_X => [nw, sw],
            _ => unreachable!(),
        })
}

#[derive(Clone, Copy)]
pub(super) struct Span {
    x: f32,
    bottom: f32,
    top: f32,
    // Align the turf fringe to the original surface, even when clipped.
    turf: f32,
}

pub(super) enum Side {
    Hidden,
    Full,
    Clipped(Span, Span, Option<Span>),
}

impl Side {
    pub(super) fn between(block: Block, other: Block, normal: IVec3) -> Self {
        let [bottom, top] = edge(block, normal);
        let [other_bottom, other_top] = edge(other, -normal);
        // An upright neighbor obscures the lower interval and an inverted
        // neighbor obscures the upper one. Its left is our right.
        let mut limit = if other.inverted() {
            other_bottom
        } else {
            other_top
        };
        limit.reverse();
        let span = |x: f32| {
            let at = |[a, b]: [f32; 2]| a + x * (b - a);
            let low = at(bottom);
            let high = at(top);
            let cut = at(limit);
            let (lo, hi) = if other.inverted() {
                (low, high.min(cut))
            } else {
                (low.max(cut), high)
            };
            Span {
                x,
                bottom: lo,
                top: hi,
                turf: if block.inverted() { low } else { high },
            }
        };
        let left = span(0.);
        let right = span(1.);
        // Only one of the block's two bounds can slope. If it crosses the
        // neighbor, split there. Opposite mounts can leave both halves visible.
        let surface = if block.inverted() { bottom } else { top };
        let [a, b] = [surface[0] - limit[0], surface[1] - limit[1]];
        let mid = if a * b < 0. {
            let mut s = span(a / (a - b));
            if block.inverted() == other.inverted() {
                // Both limits meet at the same point, including at thirds
                // where separate floating point expressions can differ.
                s.top = s.turf;
                s.bottom = s.turf;
            }
            Some(s)
        } else {
            None
        };
        if left.bottom >= left.top
            && right.bottom >= right.top
            && mid.is_none_or(|m| m.bottom >= m.top)
        {
            Self::Hidden
        } else if left.bottom == 0. && right.bottom == 0. && left.top == 1. && right.top == 1. {
            Self::Full
        } else {
            Self::Clipped(left, right, mid)
        }
    }

    pub(super) fn emit(self, vertices: &mut Vec<Vertex>, quad: [Vertex; 4], grass: bool) {
        let Self::Clipped(left, right, mid) = self else {
            if matches!(self, Self::Full) {
                vertices.extend(quad);
            }
            return;
        };
        let [a, b, _, d] = quad;
        let origin = Vec3::from_array(a.position);
        let u = Vec3::from_array(b.position) - origin;
        let visibility = quad.map(Vertex::visibility);
        let vertex = |s: Span, y: f32| {
            let mut v = a;
            let position = origin + u * s.x + Vec3::Y * y;
            v.position = position.to_array();
            // The UV mapping may be turned or flipped by the block rotation.
            for (i, uv) in v.material[..2].iter_mut().enumerate() {
                let base = f32::from(a.uv()[i]);
                let du = f32::from(b.uv()[i]) - base;
                let dv = f32::from(d.uv()[i]) - base;
                *uv = (base + du * s.x + dv * y).round() as i8;
            }
            if grass {
                v.material[1] = ((s.turf - y).abs() * f32::from(UV_SCALE)).round() as i8;
            }
            // Repack only after interpolating visibility independently of UV.
            let interpolate = |[a, b, c, d]: [u8; 4]| {
                let lerp = |v, w| f32::from(v) * (1. - s.x) + f32::from(w) * s.x;
                (lerp(a, b) * (1. - y) + lerp(d, c) * y).round() as u8
            };
            v.set_visibility([0, 1].map(|i| interpolate(visibility.map(|levels| levels[i]))));
            for i in 0..3 {
                v.light[i] = interpolate(quad.map(|corner| corner.light[i]));
            }
            // Owner bits are the corners shared by both horizontal endpoints,
            // plus the axis at its high end for an original left/right vertex.
            let (owner, vertical) = if s.x == 0. {
                (a.light[3], 4)
            } else if s.x == 1. {
                (b.light[3], 12)
            } else {
                (a.light[3] & b.light[3], 0)
            };
            let edges = vertical | u8::from(y == s.bottom) | (u8::from(y == s.top) << 1);
            v.light[3] = owner | (u8::from(y == 1.) << 1) | (edges << 4);
            v
        };
        let mut emit = |l: Span, r: Span| {
            if l.top > l.bottom || r.top > r.bottom {
                vertices.extend([
                    vertex(l, l.bottom),
                    vertex(r, r.bottom),
                    vertex(r, r.top),
                    vertex(l, l.top),
                ]);
            }
        };
        if let Some(m) = mid {
            emit(left, m);
            emit(m, right);
        } else {
            emit(left, right);
        }
    }
}

/// Fold corner pieces along the diagonal with unequal heights. A repeated
/// vertex makes the second indexed triangle of each folded half degenerate.
pub(super) fn cap(vertices: &mut Vec<Vertex>, block: Block, mut quad: [(Vertex, Vec3); 4]) {
    let [bottom, top] = block.bounds_at_corners();
    // Top windings start SW, SE, NE, NW. Downward normals reverse X.
    let heights = if block.inverted() {
        let [nw, ne, se, sw] = bottom;
        [se, sw, nw, ne]
    } else {
        let [nw, ne, se, sw] = top;
        [sw, se, ne, nw]
    };
    let cell_y = quad[0].0.position[1] - if block.inverted() { 0. } else { 1. };
    for ((v, _), h) in quad.iter_mut().zip(heights) {
        v.position[1] = cell_y + h;
        // A bent underside is visible from the side as well as below.
        v.light[3] = (v.light[3] & !10) | (u8::from(h == 1.) << 1);
    }
    let mut emit = |face: [(Vertex, Vec3); 4]| {
        let [a, b, c, _] = face.map(|(v, _)| Vec3::from_array(v.position));
        let outward = (b - a).cross(c - a).with_y(0.);
        let direction = (outward * 2.).as_ivec3().signum();
        let base = if block.inverted() {
            IVec3::NEG_Y
        } else {
            IVec3::Y
        };
        let change = (face_light(direction) - face_light(base)) * (outward.length() * 0.5 * 200.);
        vertices.extend(face.map(|(mut v, sun)| {
            for (channel, delta) in v.light.iter_mut().zip((sun * change).to_array()) {
                *channel = (f32::from(*channel) + delta).round() as u8;
            }
            v
        }));
    };
    if block.shape().profile() == Shape::Ramp {
        emit(quad);
    } else {
        if heights[0] == heights[2] {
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
        Shape::ALL.into_iter().skip(1).flat_map(|shape| {
            let id = Block::GRASS.with_shape(shape).unwrap().id();
            (0..16)
                .step_by(2)
                .filter_map(move |orientation| Block::new(id, 31, orientation))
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
                assert!(v.uv().iter().all(|n| (0..=UV_SCALE).contains(n)));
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
                let bottom = block.bottom_height(center.x, center.z);
                let grade = if block.shape().is_shallow() { 0.5 } else { 1. };
                let slope = if normal.y > 0. {
                    assert!((center.y - height).abs() < 1e-5);
                    top += 1;
                    !block.inverted()
                } else if normal.y < 0. {
                    assert!((center.y - bottom).abs() < 1e-5);
                    base += 1;
                    block.inverted()
                } else {
                    assert!(center.y < height && center.y > bottom);
                    continue;
                };
                assert_eq!(normal.y.abs(), 1.);
                assert_eq!(
                    normal.length_squared(),
                    if slope { 1. + grade * grade } else { 1. }
                );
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
                        // All intersections occur at halves or thirds. Integrate
                        // the exposed height exactly on sixths, independently
                        // of the mesh's choice of splitting positions.
                        let expected: f32 = (0..6)
                            .map(|i| {
                                let t = (i as f32 + 0.5) / 6. - 0.5;
                                let s = face + Vec3::Y.cross(normal) * t;
                                let o = s - normal;
                                let lo = here.bottom_height(s.x, s.z);
                                let hi = here.surface_height(s.x, s.z);
                                let bottom = lo.max(there.bottom_height(o.x, o.z));
                                let top = hi.min(there.surface_height(o.x, o.z));
                                (hi - lo - (top - bottom).max(0.)) / 6.
                            })
                            .sum();
                        assert!(
                            (area - expected).abs() < 2e-6,
                            "{here:?} against {there:?} at {n} has area {area}, expected {expected}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn only_a_pair_of_flat_caps_can_seal_a_vertical_seam() {
        let p = i64vec3(3, SIDE - 1, 3);
        let q = p + I64Vec3::Y;
        let mut world = World::default();
        let piece = |shape, rotation| {
            let id = Block::STONE.with_shape(shape).unwrap().id();
            Block::new(id, 0, rotation).unwrap()
        };
        for lower in [
            Block::STONE,
            piece(Shape::LowRamp, 0),
            piece(Shape::LowInner, 2),
        ] {
            for upper in [
                Block::STONE,
                piece(Shape::HighRamp, 0),
                piece(Shape::HighInner, 2),
            ] {
                world.set(p, lower);
                world.set(q, upper);
                let flat_top = lower.shape() == Shape::Cube || lower.inverted();
                let flat_base = upper.shape() == Shape::Cube || !upper.inverted();
                for (cell, normal, flat) in [(p, 1., flat_top), (q, -1., flat_base)] {
                    let vertices = build(&world, chunk_of(cell));
                    let mut area = 0.;
                    for [a, b, c] in triangles(&vertices, cell) {
                        let ny = (b - a).cross(c - a).y;
                        if ny * normal > 0. {
                            area += ny.abs() * 0.5;
                            let horizontal = a.y == b.y && b.y == c.y;
                            assert_eq!(horizontal, flat);
                        }
                    }
                    assert_eq!(area, if flat_top && flat_base { 0. } else { 1. });
                }
            }
        }
    }

    #[test]
    fn clipped_intersections_interpolate_each_visibility_channel_separately_from_uv() {
        let upright = Block::GRASS.with_shape(Shape::Ramp).unwrap();
        let id = Block::AMBER.with_shape(Shape::LowRamp).unwrap().id();
        let hanging = Block::new(id, 0, 2).unwrap();
        let quad = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(x, y)| {
            let p = Vec3::new(f32::from(x), f32::from(y), 0.);
            let mut v = Vertex::new(p, [x, 1 - y, 1, 0], Vec3::ONE);
            v.set_visibility([15 * x as u8, 15 * y as u8]);
            v
        });
        for grass in [false, true] {
            let mut vertices = Vec::new();
            Side::between(upright, hanging, IVec3::X).emit(&mut vertices, quad, grass);
            assert_eq!(vertices.len(), 8);
            for v in vertices {
                let [x, y, _] = v.position;
                assert_eq!(v.visibility(), [x, y].map(|n| (n * 15.).round() as u8));
                assert_eq!(v.uv()[0], (x * 12.).round() as i8);
                let top = if grass {
                    upright.surface_height(1., 1. - x)
                } else {
                    1.
                };
                assert_eq!(v.uv()[1], ((top - y) * 12.).round() as i8);
            }
        }
    }

    #[test]
    fn a_crossing_can_expose_two_quads_without_highlighting_an_interior_edge() {
        let mut world = World::default();
        let p = i64vec3(SIDE - 1, 2, 3);
        let upright = Block::STONE.with_shape(Shape::Ramp).unwrap();
        let id = Block::AMBER.with_shape(Shape::LowRamp).unwrap().id();
        let hanging = Block::new(id, 0, 2).unwrap();
        world.set(p, upright);
        world.set(p + I64Vec3::X, hanging);
        let vertices = build(&world, chunk_of(p));
        let side: Vec<_> = vertices
            .iter()
            .filter(|v| v.position[0] == SIDE as f32 && v.face() == 1 && v.light[3] >> 4 != 0)
            .collect();
        let split: Vec<_> = side
            .into_iter()
            .filter(|v| v.position[2].fract() != 0.)
            .collect();
        assert_eq!(split.len(), 4);
        for v in split {
            assert!((v.position[2] - 10. / 3.).abs() < 1e-5);
            // No left or right outline at the shared cut.
            assert_eq!(v.light[3] >> 6, 0);
            assert_eq!(v.uv()[0], 8);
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
        assert!(floor.as_chunks::<4>().0.iter().all(|q| q[0].face() != 0));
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
                .any(|q| q[0].face() == 0 && q.iter().any(|v| v.position[1] == 0.))
        );
    }
}
