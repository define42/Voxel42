//! Fractional ambient occlusion from the four columns meeting a face corner.
//! Samples stay within the same one-cell mesh halo as visibility and lighting.
use super::{Neighbors, Vertex};
use glam::{IVec3, Vec3};
use voxel42_world::{Block, Shape};

// Integrate a linearly decreasing weight over a vertical interval. The whole
// first block has weight one. Its near half contributes three times as much
// as its far half, so a hanging piece leaves more light beneath it.
fn interval(low: f32, high: f32) -> f32 {
    let remaining = |y: f32| (1. - y.clamp(0., 1.)).powi(2);
    remaining(low) - remaining(high)
}

fn coverage(block: Block, corner: IVec3, start: f32) -> f32 {
    if !block.is_solid() {
        return 0.;
    }
    if block.shape() == Shape::Cube {
        return if start == 0. {
            1.
        } else {
            interval(start, start + 1.)
        };
    }
    // Sample on either side of the corner diagonal. A single tap on it
    // can't distinguish the two folded shapes from a straight ramp.
    let p = corner.as_vec3();
    let near = p.lerp(Vec3::splat(0.5), 0.25);
    let far = p.lerp(Vec3::splat(0.5), 0.75);
    let sample = |x, z| {
        let height = block.thickness(x, z);
        if block.inverted() == (corner.y == 1) {
            interval(start, start + height)
        } else {
            interval(start + 1. - height, start + 1.)
        }
    };
    (sample(near.x, far.z) + sample(far.x, near.z)) * 0.5
}

impl Neighbors<'_> {
    pub(super) fn accessibility(
        &self,
        cells: [IVec3; 4],
        blocks: [Block; 4],
        point: IVec3,
        recess: f32,
    ) -> f32 {
        let [a, b, c, d] = std::array::from_fn(|i| {
            let corner = point - cells[i];
            if recess == 0. {
                return coverage(blocks[i], corner, 0.);
            }
            // Sloped caps can meet another surface a half or a whole cell
            // below the nominal face. Start the integral at the real vertex.
            let inward = if corner.y == 0 {
                IVec3::NEG_Y
            } else {
                IVec3::Y
            };
            let inside = self.get(cells[i] + inward);
            let lower = coverage(inside, corner, recess - 1.);
            if recess == 1. {
                lower
            } else {
                lower + coverage(blocks[i], corner, recess)
            }
        });
        // Two opposing walls close the diagonal gap. Weight that extra
        // occlusion by their coverage and the gap left by the other pair.
        // Opposite sums keep shared corners identical across chunk seams.
        let closed = a * d * ((1. - b) * (1. - c)) + b * c * ((1. - a) * (1. - d));
        1. - 0.135 * ((a + d) + (b + c) + closed).min(3.)
    }
}

// Connect the most similarly lit pair of corners so one dark contact does
// not streak across the whole face. Never change a folded cap's geometry.
pub(super) fn emit_planar(vertices: &mut Vec<Vertex>, mut quad: [Vertex; 4]) {
    let [a, b, c, d] = quad.map(|v| {
        let [r, g, b, _] = v.light;
        u16::from(r) + u16::from(g) + u16::from(b)
    });
    if a.abs_diff(c) > b.abs_diff(d) {
        quad.rotate_left(1);
    }
    vertices.extend(quad);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build;
    use glam::{I64Vec3, i64vec3};
    use voxel42_world::{SIDE, World, chunk_of};

    #[test]
    fn disabling_occlusion_leaves_corner_lighting_unscaled() {
        use crate::lighting::{Light, LightMap};
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::GRASS);
        world.set(i64vec3(1, 1, 0), Block::STONE);
        let lights = LightMap::uniform(Light::SKY);
        let corner = |enabled| {
            crate::mesh::build_chunk_with_ao(&world, I64Vec3::ZERO, &lights, enabled)
                .0
                .into_iter()
                .find(|v| v.face() == 0 && v.position == [1., 1., 0.])
                .unwrap()
        };
        let shaded = corner(true);
        let open = corner(false);
        assert_eq!(open.visibility(), [15, 15]);
        assert!(shaded.light[0] < open.light[0]);
        assert!(shaded.night[2] < open.night[2]);
    }

    #[test]
    fn near_material_shades_more_than_a_hanging_or_thinner_piece() {
        let piece = |shape, roll| Block::shaped(Block::STONE.id(), 0, roll, shape).unwrap();
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::GRASS);
        let mut corner = |block| {
            world.set(i64vec3(1, 1, 0), block);
            build(&world, I64Vec3::ZERO)
                .into_iter()
                .find(|v| v.face() == 0 && v.position == [1., 1., 0.])
                .unwrap()
        };
        let samples = [
            Block::STONE,
            piece(Shape::HighRamp, 0),
            piece(Shape::LowRamp, 0),
            piece(Shape::LowRamp, 2),
            Block::AIR,
        ]
        .map(&mut corner);
        for pair in samples.windows(2) {
            assert!(pair[0].light[0] < pair[1].light[0]);
            assert!(pair[0].night[2] <= pair[1].night[2]);
        }
        assert_eq!(samples[4].night, [48, 66, 98, 0]);
        assert_eq!(samples[4].light, corner(Block::LONG_GRASS).light);
        let [outer, ramp, inner] =
            [Shape::Outer, Shape::Ramp, Shape::Inner].map(|s| coverage(piece(s, 0), IVec3::X, 0.));
        assert!(outer < ramp && ramp < inner);
    }

    #[test]
    fn slope_and_flat_surface_match_across_a_distant_chunk_boundary_after_edits() {
        let seam = i64vec3(1 << 60, 0, -(1 << 60));
        for roll in [0, 2] {
            let mut world = World::default();
            let ramp = seam - I64Vec3::Z;
            let flat = if roll == 0 {
                seam - I64Vec3::Y
            } else {
                seam + I64Vec3::Y
            };
            let tip = if roll == 0 { seam } else { flat };
            for (p, shape) in [(flat, Shape::Cube), (ramp, Shape::LowRamp)] {
                world.set(p, Block::shaped(Block::GRASS.id(), 0, roll, shape).unwrap());
            }
            let mut sample = |neighbor| {
                world.set(seam - I64Vec3::X, neighbor);
                let [a, b] = [ramp, flat].map(|cell| {
                    let key = chunk_of(cell);
                    let pos = (tip - key * SIDE).as_vec3().to_array();
                    let v = build(&world, key)
                        .into_iter()
                        .find(|v| v.face() == 0 && v.position == pos)
                        .unwrap();
                    (
                        [v.light[0], v.light[1], v.light[2]],
                        v.night,
                        v.visibility(),
                    )
                });
                assert_eq!(a, b);
                a
            };
            let clear = sample(Block::AIR);
            let wall = sample(Block::STONE);
            assert!(wall.0[0] < clear.0[0] && wall.1[2] < clear.1[2]);
            assert_eq!(sample(Block::AIR), clear);
        }
    }

    #[test]
    fn an_isolated_dark_corner_never_crosses_the_center_of_a_planar_face() {
        for x in [-1, 1] {
            for z in [-1, 1] {
                let mut world = World::default();
                world.set(I64Vec3::ZERO, Block::GRASS);
                world.set(i64vec3(x, 1, z), Block::STONE);
                let mesh = build(&world, I64Vec3::ZERO);
                let quad = mesh
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .find(|q| q[0].face() == 0)
                    .unwrap();
                assert_eq!(quad.iter().filter(|v| v.light[0] < 200).count(), 1);
                for i in [0, 2] {
                    assert_eq!(quad[i].light[0], 200);
                    assert_eq!(quad[i].night, [48, 66, 98, 0]);
                }
            }
        }
    }
}
