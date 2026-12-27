//! Mesh the actual exposed intervals of a cell's four sides. Both the cap
//! and the collision code use the same surface triangles from the world crate.
use super::{UV_SCALE, Vertex, occlusion::emit_planar};
use glam::{IVec3, Vec3};
use voxel42_world::{Block, Shape};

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
    Segments(Block, Block, IVec3, usize),
}

impl Side {
    pub(super) fn between(block: Block, other: Block, normal: IVec3) -> Self {
        let steps = block
            .shape()
            .subdivisions()
            .max(other.shape().subdivisions());
        if steps > 1 {
            Self::Segments(block, other, normal, steps)
        } else {
            Self::segment(block, other, normal, 0., 1.)
        }
    }

    fn segment(block: Block, other: Block, normal: IVec3, start: f32, end: f32) -> Self {
        let [[lo, hi], [lo2, hi2]] = [start, end].map(|x| block.edge_at(normal, x));
        let bottom = [lo, lo2];
        let top = [hi, hi2];
        // An upright neighbor obscures the lower interval and an inverted
        // neighbor obscures the upper one. Its left is our right.
        let limit = [start, end].map(|x| {
            let [lo, hi] = other.edge_at(-normal, 1. - x);
            if other.inverted() { lo } else { hi }
        });
        let span = |t: f32| {
            let x = start + t * (end - start);
            let at = |[a, b]: [f32; 2]| a + t * (b - a);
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
        } else if start == 0.
            && end == 1.
            && left.bottom == 0.
            && right.bottom == 0.
            && left.top == 1.
            && right.top == 1.
        {
            Self::Full
        } else {
            Self::Clipped(left, right, mid)
        }
    }

    pub(super) fn emit(self, vertices: &mut Vec<Vertex>, quad: [Vertex; 4], grass: bool) {
        let (left, right, mid) = match self {
            Self::Hidden => return,
            Self::Full => return emit_planar(vertices, quad),
            Self::Segments(block, other, normal, steps) => {
                let width = 1. / steps as f32;
                for i in 0..steps {
                    let start = i as f32 * width;
                    Self::segment(block, other, normal, start, start + width)
                        .emit(vertices, quad, grass);
                }
                return;
            }
            Self::Clipped(l, r, m) => (l, r, m),
        };
        let [a, b, _, d] = quad;
        let origin = Vec3::from_array(a.position);
        let u = Vec3::from_array(b.position) - origin;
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
            interpolate_light(&mut v, quad, s.x, y);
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
                emit_planar(
                    vertices,
                    [
                        vertex(l, l.bottom),
                        vertex(r, r.bottom),
                        vertex(r, r.top),
                        vertex(l, l.top),
                    ],
                );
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

/// The packed visibility nibbles and UV coordinates share bytes but
/// need independent interpolation at the new vertices.
fn interpolate_light(v: &mut Vertex, quad: [Vertex; 4], u: f32, w: f32) {
    let interpolate = |[a, b, c, d]: [u8; 4]| {
        let lerp = |v, w| f32::from(v) * (1. - u) + f32::from(w) * u;
        (lerp(a, b) * (1. - w) + lerp(d, c) * w).round() as u8
    };
    let visibility = quad.map(Vertex::visibility);
    v.set_visibility([0, 1].map(|i| interpolate(visibility.map(|levels| levels[i]))));
    for i in 0..3 {
        v.light[i] = interpolate(quad.map(|corner| corner.light[i]));
        v.night[i] = interpolate(quad.map(|corner| corner.night[i]));
    }
}

/// A steep lower piece has a flat terrace at full height. The matching
/// upper piece only occupies the cells above that terrace. Both transitions
/// follow the half-cell grid so a triangle's interior determines coverage.
pub(super) fn detailed_cap(
    vertices: &mut Vec<Vertex>,
    block: Block,
    other: Block,
    cell: IVec3,
    top: bool,
    quad: [Vertex; 4],
) {
    let bent = top != block.inverted();
    let steps = block.shape().subdivisions().max(2);
    let vertex = |p: Vec3| {
        let u = if top { p.x } else { 1. - p.x };
        let w = 1. - p.z;
        let y = if bent { p.y } else { 1. };
        let height = if top { y } else { 1. - y };
        let [a, b, _, d] = quad;
        let mut v = a;
        v.position = (cell.as_vec3() + Vec3::new(p.x, height, p.z)).to_array();
        for (i, uv) in v.material[..2].iter_mut().enumerate() {
            let base = f32::from(a.uv()[i]);
            let du = f32::from(b.uv()[i]) - base;
            let dv = f32::from(d.uv()[i]) - base;
            *uv = (base + du * u + dv * w).round() as i8;
        }
        interpolate_light(&mut v, quad, u, w);
        v.light[3] = u8::from(p.x == 1.)
            | (u8::from(height == 1.) << 1)
            | (u8::from(p.z == 1.) << 2)
            | (u8::from(!top) << 3);
        v
    };
    let visible = |triangle: [Vec3; 3]| {
        if triangle.iter().all(|p| p.y == 0.) {
            return false;
        }
        if other.is_solid() && (!bent || triangle.iter().all(|p| p.y == 1.)) {
            let center = (triangle[0] + triangle[1] + triangle[2]) / 3.;
            let h = other.thickness(center.x, center.z);
            if h == 1. || (top != other.inverted() && h > 0.) {
                return false;
            }
        }
        true
    };
    // Each grid square supplies [a,b,c] and [a,c,d], exactly the shared
    // index buffer's diagonal. Clip each half before sharing its vertices.
    let mut pending = None;
    block.for_each_triangle(steps, |triangle| {
        let Some(first) = pending.take() else {
            pending = Some(triangle);
            return;
        };
        debug_assert_eq!([first[0], first[2]], [triangle[0], triangle[1]]);
        let (half, fourth) = match (visible(first), visible(triangle)) {
            (true, true) => (first, Some(triangle[2])),
            (true, false) => (first, None),
            (false, true) => (triangle, None),
            (false, false) => return,
        };
        let [a, b, c] = half.map(vertex);
        // Reverse the winding for ceilings. Only a lone triangle needs padding.
        let (a, c) = if top { (a, c) } else { (c, a) };
        vertices.extend([a, b, c, fourth.map_or(c, vertex)]);
    });
    debug_assert!(pending.is_none());
}

pub(super) fn cap_heights(block: Block) -> [f32; 4] {
    let [bottom, top] = block.bounds_at_corners();
    // Top windings start SW, SE, NE, NW. Downward normals reverse X.
    if block.inverted() {
        let [nw, ne, se, sw] = bottom;
        [se, sw, nw, ne]
    } else {
        let [nw, ne, se, sw] = top;
        [sw, se, ne, nw]
    }
}

/// Fold corner pieces along the diagonal with unequal heights.
pub(super) fn cap(
    vertices: &mut Vec<Vertex>,
    block: Block,
    mut quad: [Vertex; 4],
    heights: [f32; 4],
) {
    let cell_y = quad[0].position[1] - if block.inverted() { 0. } else { 1. };
    for (v, h) in quad.iter_mut().zip(heights) {
        v.position[1] = cell_y + h;
        // A bent underside is visible from the side as well as below.
        v.light[3] = (v.light[3] & !10) | (u8::from(h == 1.) << 1);
    }
    if matches!(block.shape().profile(), Shape::Cube | Shape::Ramp) {
        emit_planar(vertices, quad);
    } else {
        if heights[0] == heights[2] {
            quad.rotate_left(1);
        }
        vertices.extend(quad);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build;
    use glam::{I64Vec3, i64vec3};
    use voxel42_world::{SIDE, World, chunk_of};

    fn slopes(material: Block) -> impl Iterator<Item = Block> {
        Shape::ALL.into_iter().skip(1).flat_map(move |shape| {
            (0..16)
                .step_by(2)
                .filter_map(move |ori| Block::shaped(material.id(), 31, ori, shape))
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
    fn intact_folded_and_curved_caps_use_both_triangles_of_each_quad() {
        for shape in [
            Shape::LowOuter,
            Shape::HighInner,
            Shape::Dome,
            Shape::Saddle,
        ] {
            for pose in (0..16).step_by(2) {
                let block = Block::shaped(Block::STONE.id(), 0, pose, shape).unwrap();
                let mut world = World::default();
                world.set(I64Vec3::ZERO, block);
                let mesh = build(&world, I64Vec3::ZERO);
                let caps: Vec<_> = mesh
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|quad| quad[0].face() == 0)
                    .collect();
                assert_eq!(caps.len(), shape.subdivisions().pow(2));
                for quad in caps {
                    let [a, b, c, d] = quad.map(|v| Vec3::from_array(v.position));
                    for area in [(b - a).cross(c - a).y, (c - a).cross(d - a).y] {
                        assert_ne!(area, 0.);
                        assert_eq!(area < 0., block.inverted());
                    }
                }
            }
        }
    }

    #[test]
    fn every_solid_mesh_matches_its_slope_and_material_in_all_directions() {
        let p = i64vec3((1 << 60) + 1, -3, -(1 << 54) + 2);
        for block in Block::SOLIDS.into_iter().flat_map(slopes) {
            let mut world = World::default();
            world.set(p, block);
            let vertices = build(&world, chunk_of(p));
            assert!(vertices.iter().all(|v| v.material[3] == block.id() as i8));
            let (mut top, mut base) = (0., 0.);
            for [a, b, c] in triangles(&vertices, p) {
                let normal = (b - a).cross(c - a);
                if normal == Vec3::ZERO {
                    continue;
                }
                let center = (a + b + c) / 3.;
                let height = block.surface_height(center.x, center.z);
                let bottom = block.bottom_height(center.x, center.z);
                let grade = if block.shape().is_slab() {
                    0.
                } else if block.shape().is_quarter() {
                    0.25
                } else if block.shape().is_shallow() {
                    0.5
                } else {
                    1.
                };
                let slope = if normal.y > 0. {
                    assert!((center.y - height).abs() < 1e-5);
                    top += normal.y * 0.5;
                    !block.inverted()
                } else if normal.y < 0. {
                    assert!((center.y - bottom).abs() < 1e-5);
                    base -= normal.y * 0.5;
                    block.inverted()
                } else {
                    assert!(center.y < height && center.y > bottom);
                    continue;
                };
                if block.shape().subdivisions() > 1 {
                    continue;
                }
                assert_eq!(normal.y.abs(), 1.);
                assert_eq!(
                    normal.length_squared(),
                    if slope { 1. + grade * grade } else { 1. }
                );
            }
            let area = match block.shape() {
                Shape::SteepHighRamp => 0.5,
                Shape::SteepHighInner => 0.75,
                Shape::SteepHighOuter => 0.25,
                _ => 1.,
            };
            assert_eq!((top, base), (area, area), "{block:?}");
        }
    }

    #[test]
    fn clipped_faces_cover_only_the_exposed_area_across_chunk_seams() {
        // Keep the exhaustive pose matrix for the original slopes and
        // exercise all additional profiles in upright and flipped form.
        let blocks: Vec<_> = slopes(Block::GRASS)
            .filter(|b| (b.shape() as u8) < 10 || b.orientation() < 4)
            .chain([Block::STONE])
            .collect();
        let p = i64vec3(-1, 7, SIDE - 1);
        for axis in [I64Vec3::X, I64Vec3::Z] {
            let q = p + axis;
            let mut world = World::default();
            for &a in &blocks {
                for &b in &blocks {
                    let simple = (a.shape() as u8) < 10 && (b.shape() as u8) < 10;
                    // Sample opposing sides with different gradients and
                    // subdivisions without rebuilding every curved pair.
                    if !simple
                        && !(b.orientation() < 4
                            && matches!(
                                b.shape(),
                                Shape::Cube
                                    | Shape::Outer
                                    | Shape::QuarterRamp3
                                    | Shape::SteepHighInner
                                    | Shape::CoveRamp
                                    | Shape::Saddle
                            ))
                    {
                        continue;
                    }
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
                        // Sixth intervals are exact for the original slopes.
                        // Integrate the newer piecewise-linear curves with a
                        // fine midpoint rule independent of the mesh splits.
                        let samples = if simple { 6 } else { 128 };
                        let expected: f32 = (0..samples)
                            .map(|i| {
                                let t = (i as f32 + 0.5) / samples as f32 - 0.5;
                                let s = face + Vec3::Y.cross(normal) * t;
                                let o = s - normal;
                                let lo = here.bottom_height(s.x, s.z);
                                let hi = here.surface_height(s.x, s.z);
                                let bottom = lo.max(there.bottom_height(o.x, o.z));
                                let top = hi.min(there.surface_height(o.x, o.z));
                                (hi - lo - (top - bottom).max(0.)) / samples as f32
                            })
                            .sum();
                        assert!(
                            (area - expected).abs() < if simple { 2e-6 } else { 1e-4 },
                            "{here:?} against {there:?} at {n} has area {area}, expected {expected}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn steep_pairs_close_only_the_contact_area_across_vertical_chunk_seams() {
        let p = i64vec3(3, SIDE - 1, 3);
        let q = p + I64Vec3::Y;
        let mut world = World::default();
        for (lower, upper, coverage) in [
            (Shape::SteepLowRamp, Shape::SteepHighRamp, 0.5),
            (Shape::SteepLowInner, Shape::SteepHighInner, 0.75),
            (Shape::SteepLowOuter, Shape::SteepHighOuter, 0.25),
        ] {
            for pose in (0..16).step_by(2) {
                let piece = |shape| Block::shaped(1, 0, pose, shape).unwrap();
                let (a, b) = if pose % 4 == 0 { (p, q) } else { (q, p) };
                world.set(a, piece(lower));
                world.set(b, piece(upper));
                let exposed = |world: &World, cell: I64Vec3| -> f32 {
                    let mesh = build(world, chunk_of(cell));
                    let y = if cell == p { 1. } else { 0. };
                    triangles(&mesh, cell)
                        .filter(|tri| tri.iter().all(|v| v.y == y))
                        .map(|[a, b, c]| (b - a).cross(c - a).y.abs() * 0.5)
                        .sum()
                };
                assert_eq!(exposed(&world, a), 0.);
                assert_eq!(exposed(&world, b), 0.);
                world.set(a, Block::STONE);
                assert_eq!(exposed(&world, a), 1. - coverage);
                assert_eq!(exposed(&world, b), 0.);
            }
        }
    }

    #[test]
    fn only_a_pair_of_flat_caps_can_seal_a_vertical_seam() {
        let p = i64vec3(3, SIDE - 1, 3);
        let q = p + I64Vec3::Y;
        let mut world = World::default();
        let piece = |shape, rotation| Block::shaped(Block::STONE.id(), 0, rotation, shape).unwrap();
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
        let hanging = Block::shaped(Block::AMBER.id(), 0, 2, Shape::LowRamp).unwrap();
        let quad = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(x, y)| {
            let p = Vec3::new(f32::from(x), f32::from(y), 0.);
            let mut v = Vertex::new(p, [x, 1 - y, 1, 0], Vec3::ONE);
            v.set_visibility([15 * x as u8, 15 * y as u8]);
            v.night = [60 * x as u8, 120 * y as u8, 30, 0];
            v
        });
        for grass in [false, true] {
            let mut vertices = Vec::new();
            Side::between(upright, hanging, IVec3::X).emit(&mut vertices, quad, grass);
            assert_eq!(vertices.len(), 8);
            for v in vertices {
                let [x, y, _] = v.position;
                assert_eq!(v.visibility(), [x, y].map(|n| (n * 15.).round() as u8));
                assert_eq!(
                    v.night,
                    [(60. * x).round() as u8, (120. * y).round() as u8, 30, 0]
                );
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
        let hanging = Block::shaped(Block::AMBER.id(), 0, 2, Shape::LowRamp).unwrap();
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
