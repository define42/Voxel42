use crate::texture;
use bytemuck::{Pod, Zeroable};
use glam::{I64Vec3, IVec3, Vec3, i64vec3, ivec3, vec3};
use voxel42_world::{Block, Mapping, SIDE, Shape, World, noise};

pub mod explorer;
pub mod foliage;
mod plant;
mod slope;
pub mod view;

// Side intersections can fall at half, quarter or third tile coordinates.
const UV_SCALE: i8 = 12;
// A folded cap, a flat base, and at most two quads on each side when
// inverted pieces cross. Cubes need at most six faces.
// Each plant model is drawn separately with this same index buffer.
const MAX_QUADS: u32 = 2 + 1 + 4 * 2;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    position: [f32; 3],
    // UV in twelfths, face + 4 * mapping, atlas row. Negative rows
    // are sky (-1) and explorer fabric (-3).
    material: [i8; 4],
    // RGB lighting. Last byte holds XYZ high corner bits (0..2), downward
    // face (bit 3), and clipped side edges (bits 4..7).
    light: [u8; 4],
    // Cedar axis offset, plant motion parameters, or ground shadow radius.
    // These are mutually exclusive by material mapping.
    grain: [i16; 2],
}

impl Vertex {
    #[cfg(test)]
    fn face(self) -> i8 {
        self.material[2] & 3
    }

    fn new(position: Vec3, material: [i8; 4], light: Vec3) -> Self {
        let [r, g, b] = (light * 200.).round().to_array();
        Self {
            position: position.to_array(),
            material: [
                material[0] * UV_SCALE,
                material[1] * UV_SCALE,
                material[2],
                material[3],
            ],
            // The shader rescales this to support values up to 1.275.
            light: [r as u8, g as u8, b as u8, 0],
            grain: [0; 2],
        }
    }
}

pub fn sky() -> [Vertex; 3] {
    [[-1., -1., 1.], [3., -1., 1.], [-1., 3., 1.]]
        .map(|p| Vertex::new(Vec3::from_array(p), [0, 0, 0, -1], Vec3::ONE))
}

const CORNERS: [(i32, i32); 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
const NORMALS: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Y,
    IVec3::NEG_Y,
    IVec3::Z,
    IVec3::NEG_Z,
];

/// One index buffer sized for the largest possible chunk batch.
pub fn quad_indices() -> Vec<u32> {
    (0..MAX_QUADS * (SIDE as u32).pow(3))
        .flat_map(|i| [0, 1, 2, 0, 2, 3].map(|j| i * 4 + j))
        .collect()
}

/// Cache the chunks needed by face, occlusion and shadow samples. Meshing a
/// solid chunk now does 27 hash lookups instead of at least 24,576.
struct Neighbors<'a> {
    cells: [Option<&'a [Block]>; 27],
}

impl<'a> Neighbors<'a> {
    fn new(world: &'a World, key: I64Vec3) -> Self {
        Self {
            cells: std::array::from_fn(|i| {
                let i = i as i64;
                world.chunk_blocks(key + i64vec3(i % 3, i / 9, i / 3 % 3) - I64Vec3::ONE)
            }),
        }
    }

    #[inline]
    fn get(&self, local: IVec3) -> Block {
        let side = SIDE as i32;
        let key = local.div_euclid(IVec3::splat(side));
        let p = local.rem_euclid(IVec3::splat(side));
        let slot = 13 + key.x + 3 * key.z + 9 * key.y;
        let index = p.x + side * (p.z + side * p.y);
        self.cells[slot as usize].map_or(Block::AIR, |c| c[index as usize])
    }

    fn solid(&self, local: IVec3) -> bool {
        self.get(local).is_solid()
    }

    // Only the occupied end of a slope darkens an adjacent corner.
    fn occludes(&self, cell: IVec3, corner: IVec3) -> u8 {
        let block = self.get(cell);
        if block.shape() == Shape::Cube {
            return u8::from(block.is_solid());
        }
        let p = (corner - cell).as_vec3();
        let bottom = block.bottom_height(p.x, p.z);
        let top = block.surface_height(p.x, p.z);
        u8::from(top > bottom && (bottom..=top).contains(&p.y))
    }
}

fn face_light(normal: IVec3) -> Vec3 {
    match normal {
        IVec3::Y => vec3(1.14, 1.06, 0.96),
        IVec3::NEG_Y => vec3(0.47, 0.49, 0.66),
        IVec3::NEG_Z => vec3(1.18, 0.99, 0.86),
        IVec3::NEG_X => vec3(0.93, 0.88, 0.91),
        IVec3::X => vec3(0.75, 0.74, 0.85),
        _ => vec3(0.63, 0.65, 0.81),
    }
}

/// Keep every vertex relative to this chunk. Only the integer noise function
/// uses the absolute cell, so crossing a chunk boundary never invalidates a mesh.
pub fn build_chunk(world: &World, key: I64Vec3) -> (Vec<Vertex>, Vec<foliage::Plant>) {
    let mut vertices = Vec::new();
    let mut plants = Vec::new();
    let neighbors = Neighbors::new(world, key);
    for (p, block) in world.blocks(key) {
        let local = (p - key * SIDE).as_ivec3();
        if block.is_plant() {
            plants.push(foliage::Plant::new(local, block));
            continue;
        }
        // Preserve the per-cell tint only on individual tiles. Procedural
        // materials get their variation from the shared field instead.
        let (mapping, grain, tint) = match block.mapping() {
            Mapping::Individual => (0, [0; 2], 0.96 + (noise(p) % 11) as f32 * 0.008),
            Mapping::Continuous => (1, [0; 2], 1.),
            Mapping::Connected => {
                let g = world.grain(p);
                (
                    2 + block.orientation() as i8,
                    [g as i16, (g >> 16) as i16],
                    1.,
                )
            }
        };
        let material = block.material();
        let row = texture::atlas_row(material);
        let slope = block.shape() != Shape::Cube;
        for normal in NORMALS {
            let outer = local + normal;
            // A plant occupies the cell but cannot clip another mesh or
            // seal the ground below it. Keep the actual cell for contact shading.
            let occupant = neighbors.get(outer);
            let neighbor = if occupant.is_plant() {
                Block::AIR
            } else {
                occupant
            };
            let top = normal.y == 1;
            // Only a flat cap against a flat base seals a vertical seam.
            // Inversion moves the bent surface to the underside.
            let bent = normal.y != 0 && slope && top != block.inverted();
            if !neighbor.is_air()
                && !bent
                && (neighbor.shape() == Shape::Cube
                    || (normal.y != 0 && top != neighbor.inverted()))
            {
                continue;
            }
            let side = if normal.y == 0 && (slope || !neighbor.is_air()) {
                let side = slope::Side::between(block, neighbor, normal);
                if matches!(side, slope::Side::Hidden) {
                    continue;
                }
                side
            } else {
                slope::Side::Full
            };
            let v = if normal.y == 0 {
                IVec3::Y
            } else {
                IVec3::NEG_Z
            };
            let u = v.cross(normal);
            // Project the same world corners onto the rotated texture axes.
            // This preserves the quad diagonal and all world-space AO samples.
            let (col, tex_u, tex_v) = if block.orientation() == 0 {
                ((1 - normal.y) as i8, u, v)
            } else {
                let up = block.rotate(IVec3::Y);
                let local_y = normal.dot(up);
                let tex_v = if local_y == 0 {
                    up
                } else {
                    block.rotate(IVec3::NEG_Z)
                };
                ((1 - local_y) as i8, tex_v.cross(normal), tex_v)
            };
            let shadow = top
                && (!neighbor.is_air()
                    || (1..=8).any(|s| neighbors.solid(local + ivec3(0, 1 + s / 2, -s))));
            let light = match material {
                Block::CRYSTAL => Vec3::splat(1.12),
                _ if shadow => vec3(0.66, 0.76, 0.88),
                _ => face_light(normal),
            } * tint;

            let quad = CORNERS.map(|(i, j)| {
                let (du, dv) = (u * i, v * j);
                let corner = du + dv;
                let offset = (IVec3::ONE + normal + corner) / 2;
                let point = local + offset;
                let a = neighbors.occludes(outer + du, point);
                let b = neighbors.occludes(outer + dv, point);
                let c = neighbors.occludes(outer + du + dv, point);
                let occlusion = if a + b == 2 { 3 } else { a + b + c };
                let ao = 1.0 - 0.135 * occlusion as f32;
                let mut vertex = Vertex::new(
                    point.as_vec3(),
                    [
                        (corner.dot(tex_u) > 0) as i8,
                        (corner.dot(tex_v) < 0) as i8,
                        col + mapping * 4,
                        row,
                    ],
                    light * ao,
                );
                vertex.grain = if top && occupant.is_plant() && block.supports_plant() {
                    [(occupant.plant_radius() * 1000.) as i16, 0]
                } else {
                    grain
                };
                vertex.light[3] = (offset.x + offset.y * 2 + offset.z * 4) as u8
                    | (u8::from(normal == IVec3::NEG_Y) << 3);
                vertex
            });
            if bent {
                slope::cap(
                    &mut vertices,
                    block,
                    quad,
                    !shadow && material != Block::CRYSTAL,
                );
                continue;
            }
            side.emit(&mut vertices, quad, slope && material == Block::GRASS);
        }
    }
    (vertices, plants)
}

#[cfg(test)]
fn build(world: &World, key: I64Vec3) -> Vec<Vertex> {
    build_chunk(world, key).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(block: Block) -> Vec<Vertex> {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, block);
        build(&world, I64Vec3::ZERO)
    }

    #[test]
    fn long_grass_is_instanced_independently_across_chunk_seams() {
        let p = i64vec3(3, SIDE - 1, 5);
        let mut world = World::default();
        world.set(p, Block::GRASS);
        let before = build(&world, I64Vec3::ZERO);
        assert_eq!(before.len(), 24);
        let grass = Block::new(Block::LONG_GRASS.id(), 3, 0).unwrap();
        let top = p + I64Vec3::Y;
        world.set(top, grass);
        let after = build(&world, I64Vec3::ZERO);
        // All six faces stay visible. Only the ground's top receives the
        // small contact shadow. No crossed blades remain in the turf mesh.
        assert_eq!(after.len(), before.len());
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(old.position, new.position);
            assert_eq!(old.light, new.light);
            assert_eq!(new.grain, if new.face() == 0 { [340, 0] } else { [0; 2] });
        }
        let (solid, plants) = build_chunk(&world, I64Vec3::Y);
        assert!(solid.is_empty());
        assert_eq!(plants.len(), 1);
        assert_eq!(plants[0].offset(), vec3(3., 0., 5.));
        world.set_edit(top, Block::AIR);
        assert!(build_chunk(&world, I64Vec3::Y).1.is_empty());
        assert_eq!(
            bytemuck::cast_slice::<Vertex, u8>(&before),
            bytemuck::cast_slice::<Vertex, u8>(&build(&world, I64Vec3::ZERO))
        );
    }

    #[test]
    fn wood_end_grain_and_bark_uvs_follow_all_cube_rotations() {
        let base = single(Block::WOOD);
        let mut mappings = std::collections::HashSet::new();
        for rotation in 0..24 {
            let wood = Block::new(Block::WOOD.id(), 0, rotation).unwrap();
            let rotated = single(wood);
            assert_eq!(rotated.len(), 24);
            let tile = |v: &Vertex| [v.material[0], v.material[1], v.face(), v.material[3]];
            mappings.insert(rotated.iter().map(tile).collect::<Vec<_>>());
            for (face, quad) in NORMALS.into_iter().zip(base.as_chunks::<4>().0) {
                let world_face = wood.rotate(face);
                let index = NORMALS.iter().position(|&n| n == world_face).unwrap();
                let world_quad = &rotated[index * 4..index * 4 + 4];
                for vertex in quad {
                    // Rotate the original cube about its center using doubled
                    // vertex positions to stay in exact integer coordinates.
                    let corner = (Vec3::from_array(vertex.position) * 2. - 1.).as_ivec3();
                    let target = (wood.rotate(corner).as_vec3() + 1.) * 0.5;
                    let actual = world_quad
                        .iter()
                        .find(|v| v.position == target.to_array())
                        .unwrap();
                    assert_eq!(tile(actual), tile(vertex));
                    assert_eq!(actual.material[2] / 4, 2 + rotation as i8);
                    assert_eq!(actual.face(), (1 - face.y) as i8);
                }
            }
        }
        assert_eq!(mappings.len(), 24);
    }

    #[test]
    fn changing_state_preserves_textures_lighting_and_occlusion() {
        let mut world = World::default();
        let p = I64Vec3::ZERO;
        // Outside the current chunk, but close enough to occlude the side,
        // darken individual corners and cast a shadow across the top.
        world.set(I64Vec3::NEG_X, Block::STONE);
        world.set(i64vec3(-1, 1, 0), Block::STONE);
        world.set(i64vec3(0, 2, -2), Block::STONE);
        for kind in [Block::WOOD, Block::GRASS, Block::CRYSTAL] {
            world.set(p, kind);
            let original = build(&world, p);
            world.set(p, Block::new(kind.id(), 31, 0).unwrap());
            world.set(
                I64Vec3::NEG_X,
                Block::new(Block::STONE.id(), 31, 23).unwrap(),
            );
            let changed = build(&world, p);
            assert_eq!(
                bytemuck::cast_slice::<Vertex, u8>(&original),
                bytemuck::cast_slice::<Vertex, u8>(&changed)
            );
            world.set(p, Block::new(kind.id(), 31, 9).unwrap());
            let rotated = build(&world, p);
            let lit_face = |v: &Vertex| (v.position, v.light);
            assert!(
                original
                    .iter()
                    .map(lit_face)
                    .eq(rotated.iter().map(lit_face))
            );
        }
    }

    #[test]
    fn unknown_ids_never_alias_shader_special_rows_or_known_materials() {
        for id in [0x0105, 0xfffe, u16::MAX] {
            let vertices = single(Block::new(id, 31, 23).unwrap());
            assert_eq!(vertices.len(), 24);
            assert!(
                vertices
                    .iter()
                    .all(|v| v.material[3] == texture::atlas_row(Block::STONE))
            );
        }
    }

    #[test]
    fn hides_faces_across_chunk_boundary() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::STONE);
        assert_eq!(build(&world, I64Vec3::ZERO).len(), 24);
        world.set(I64Vec3::NEG_X, Block::STONE);
        for key in [I64Vec3::ZERO, I64Vec3::NEG_X] {
            assert_eq!(build(&world, key).len(), 20);
        }
    }

    #[test]
    fn vertices_stay_chunk_local_at_opposite_world_edges() {
        let mut world = World::default();
        let far = (1_i64 << 59) - 100;
        for key in [i64vec3(far, -2048, -far), i64vec3(-far, 2047, far)] {
            let first = key * SIDE;
            world.set(first, Block::STONE);
            world.set(first - I64Vec3::X, Block::STONE);
            let vertices = build(&world, key);
            assert_eq!(vertices.len(), 20);
            assert!(
                vertices
                    .iter()
                    .all(|v| v.position.iter().all(|&x| x == 0. || x == 1.))
            );
            let adjacent = build(&world, key - I64Vec3::X);
            assert_eq!(adjacent.len(), 20);
            assert!(adjacent.iter().any(|v| v.position[0] == SIDE as f32));
        }
    }

    #[test]
    fn digging_through_a_deep_chunk_seam_exposes_the_virtual_neighbor() {
        use glam::Vec3Swizzles;
        use voxel42_world::chunk_of;

        let mut world = World::seeded(42);
        let hole = i64vec3(1 << 60, -30_007, -(1 << 60) + 4);
        let west = chunk_of(hole - I64Vec3::X);
        world.set_edit(hole, Block::AIR);
        for dx in -1..=1 {
            for dz in -1..=1 {
                world.load_column((west + i64vec3(dx, 0, dz)).xz());
            }
        }
        assert!(world.column_keys(west.xz()).any(|key| key == west));
        let wall = build(&world, west);
        assert_eq!(wall.len(), 4);
        assert!(wall.iter().all(|v| v.position[0] == SIDE as f32));
        world.set_edit(hole, Block::STONE);
        assert!(build(&world, west).is_empty());
    }

    #[test]
    fn one_quad_has_four_packed_vertices_and_two_triangles() {
        assert_eq!(size_of::<Vertex>(), 24);
        let indices = quad_indices();
        assert_eq!(indices[..12], [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        assert_eq!(indices.len(), MAX_QUADS as usize * SIDE.pow(3) as usize * 6);
    }

    #[test]
    fn samples_match_world_at_all_chunk_corners() {
        let mut world = World::default();
        let key = i64vec3(-8, -1, 7);
        let origin = key * SIDE;
        for x in [-1, 0, SIDE - 1, SIDE] {
            for y in [-1, 0, SIDE - 1, SIDE + 4] {
                for z in [-8, 0, SIDE - 1, SIDE] {
                    let p = origin + i64vec3(x, y, z);
                    world.set(p, Block::STONE);
                    let neighbors = Neighbors::new(&world, key);
                    for offset in NORMALS.into_iter().chain([IVec3::ZERO]) {
                        let q = p + offset.as_i64vec3();
                        assert_eq!(neighbors.solid((q - origin).as_ivec3()), world.solid(q));
                    }
                }
            }
        }
    }
}
