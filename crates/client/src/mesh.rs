use bytemuck::{Pod, Zeroable};
use glam::{I64Vec3, IVec3, Vec3, i64vec3, ivec3, vec3};
use voxel42_world::{Block, SIDE, World, noise};

pub mod explorer;
pub mod view;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    position: [f32; 3],
    // 0/1 UV corners and atlas column/row. Negative rows are sky (-1),
    // plants (-2), and explorer fabric (-3).
    material: [i8; 4],
    light: [u8; 4],
}

impl Vertex {
    fn new(position: Vec3, material: [i8; 4], light: Vec3) -> Self {
        let [r, g, b] = (light * 200.).round().to_array();
        Self {
            position: position.to_array(),
            material,
            // The shader rescales this to support values up to 1.275.
            light: [r as u8, g as u8, b as u8, 0],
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

/// One index buffer for every batch. Each voxel contributes at most six
/// faces plus two crossed plant quads.
pub fn quad_indices() -> Vec<u32> {
    (0..8 * (SIDE as u32).pow(3))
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
    fn solid(&self, local: IVec3) -> bool {
        let side = SIDE as i32;
        let key = local.div_euclid(IVec3::splat(side));
        let p = local.rem_euclid(IVec3::splat(side));
        let slot = 13 + key.x + 3 * key.z + 9 * key.y;
        let index = p.x + side * (p.z + side * p.y);
        self.cells[slot as usize].is_some_and(|c| c[index as usize] != Block::Air)
    }
}

/// Keep every vertex relative to this chunk. Only the integer noise function
/// uses the absolute cell, so crossing a chunk boundary never invalidates a mesh.
pub fn build(world: &World, key: I64Vec3) -> Vec<Vertex> {
    let mut vertices = Vec::new();
    let neighbors = Neighbors::new(world, key);
    for (p, block) in world.blocks(key) {
        let n = noise(p);
        let tint = 0.96 + (n % 11) as f32 * 0.008;
        let local = (p - key * SIDE).as_ivec3();
        for normal in NORMALS {
            let outer = local + normal;
            if neighbors.solid(outer) {
                continue;
            }
            let top = normal.y == 1;
            let col = (1 - normal.y) as i8;
            let v = if normal.y == 0 {
                IVec3::Y
            } else {
                IVec3::NEG_Z
            };
            let u = v.cross(normal);
            let center = local.as_vec3() + 0.5 + normal.as_vec3() * 0.5;
            let shadow = top && (1..=8).any(|s| neighbors.solid(local + ivec3(0, 1 + s / 2, -s)));
            let light = match (block, normal) {
                (Block::Crystal, _) => Vec3::splat(1.12),
                (_, IVec3::Y) if !shadow => vec3(1.14, 1.06, 0.96),
                (_, IVec3::Y) => vec3(0.66, 0.76, 0.88),
                (_, IVec3::NEG_Y) => vec3(0.47, 0.49, 0.66),
                (_, IVec3::NEG_Z) => vec3(1.18, 0.99, 0.86),
                (_, IVec3::NEG_X) => vec3(0.93, 0.88, 0.91),
                (_, IVec3::X) => vec3(0.75, 0.74, 0.85),
                _ => vec3(0.63, 0.65, 0.81),
            } * tint;

            let quad = CORNERS.map(|(i, j)| {
                let (du, dv) = (u * i, v * j);
                let a = neighbors.solid(outer + du) as u8;
                let b = neighbors.solid(outer + dv) as u8;
                let c = neighbors.solid(outer + du + dv) as u8;
                let occlusion = if a + b == 2 { 3 } else { a + b + c };
                let ao = 1.0 - 0.135 * occlusion as f32;
                Vertex::new(
                    center + (du + dv).as_vec3() * 0.5,
                    [(i > 0) as i8, (j < 0) as i8, col, block as i8],
                    light * ao,
                )
            });
            vertices.extend(quad);
            if top && block == Block::Grass && n % 5 < 3 {
                plants(&mut vertices, center, n, light);
            }
        }
    }
    vertices
}

fn plants(vertices: &mut Vec<Vertex>, base: Vec3, n: u32, light: Vec3) {
    let h = 0.3 + (n % 7) as f32 * 0.065;
    let offset = vec3((n % 13) as f32 - 6., 0., (n % 17) as f32 - 8.) * 0.03;
    for z in [1., -1.] {
        let quad = CORNERS.map(|(i, j)| {
            let tip = Vec3::Y * if j > 0 { h } else { 0. };
            Vertex::new(
                base + offset + vec3(1., 0., z) * i as f32 * 0.33 + tip,
                [(i > 0) as i8, (j < 0) as i8, (n % 8) as i8, -2],
                light,
            )
        });
        vertices.extend(quad);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hides_faces_across_chunk_boundary() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::Stone);
        assert_eq!(build(&world, I64Vec3::ZERO).len(), 24);
        world.set(I64Vec3::NEG_X, Block::Stone);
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
            world.set(first, Block::Stone);
            world.set(first - I64Vec3::X, Block::Stone);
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
        world.set_edit(hole, Block::Air);
        for dx in -1..=1 {
            for dz in -1..=1 {
                world.load_column((west + i64vec3(dx, 0, dz)).xz());
            }
        }
        assert!(world.column_keys(west.xz()).any(|key| key == west));
        let wall = build(&world, west);
        assert_eq!(wall.len(), 4);
        assert!(wall.iter().all(|v| v.position[0] == SIDE as f32));
        world.set_edit(hole, Block::Stone);
        assert!(build(&world, west).is_empty());
    }

    #[test]
    fn one_quad_has_four_packed_vertices_and_two_triangles() {
        assert_eq!(size_of::<Vertex>(), 20);
        let indices = quad_indices();
        assert_eq!(indices[..12], [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        assert_eq!(indices.len(), 8 * SIDE.pow(3) as usize * 6);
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
                    world.set(p, Block::Stone);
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
