use bytemuck::{Pod, Zeroable};
use glam::{IVec3, Vec3, ivec3, vec3};
use voxel42_world::{Block, World, noise};

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    position: [f32; 3],
    uv: [f32; 2],
    // Atlas column and row. Negative rows are sky (-1) and plants (-2).
    tile: [f32; 2],
    light: [f32; 3],
}

pub fn sky() -> [Vertex; 3] {
    [[-1., -1., 1.], [3., -1., 1.], [-1., 3., 1.]].map(|position| Vertex {
        position,
        uv: [0.; 2],
        tile: [0., -1.],
        light: [1.; 3],
    })
}

const CORNERS: [(i32, i32); 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
const TRIANGLES: [usize; 6] = [0, 1, 2, 0, 2, 3];

/// Bake directional shading and three-neighbor ambient occlusion into visible faces.
pub fn build(world: &World, key: IVec3) -> Vec<Vertex> {
    let mut vertices = Vec::new();
    for (p, block) in world.blocks(key) {
        let n = noise(p);
        let tint = 0.96 + (n % 11) as f32 * 0.008;
        for normal in [
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ] {
            let outer = p + normal;
            if world.solid(outer) {
                continue;
            }
            let top = normal.y == 1;
            let col = match normal.y {
                1 => 0.,
                -1 => 2.,
                _ => 1.,
            };
            let v = if normal.y == 0 {
                IVec3::Y
            } else {
                IVec3::NEG_Z
            };
            let u = v.cross(normal);
            let center = p.as_vec3() + 0.5 + normal.as_vec3() * 0.5;
            let shadow = top && (1..=8).any(|s| world.solid(p + ivec3(0, 1 + s / 2, -s)));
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
                let a = world.solid(outer + du) as u8;
                let b = world.solid(outer + dv) as u8;
                let c = world.solid(outer + du + dv) as u8;
                let occlusion = if a + b == 2 { 3 } else { a + b + c };
                let ao = 1.0 - 0.135 * occlusion as f32;
                Vertex {
                    position: (center + (du + dv).as_vec3() * 0.5).to_array(),
                    uv: [(i + 1) as f32 * 0.5, (1 - j) as f32 * 0.5],
                    tile: [col, block as u8 as f32],
                    light: (light * ao).to_array(),
                }
            });
            vertices.extend(TRIANGLES.map(|i| quad[i]));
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
            let uv = [(i + 1) as f32 * 0.5, (1 - j) as f32 * 0.5];
            let tip = Vec3::Y * h * (1. - uv[1]);
            Vertex {
                position: (base + offset + vec3(1., 0., z) * i as f32 * 0.33 + tip).to_array(),
                uv,
                tile: [(n % 8) as f32, -2.],
                light: light.to_array(),
            }
        });
        vertices.extend(TRIANGLES.map(|i| quad[i]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hides_faces_across_chunk_boundary() {
        let mut world = World::default();
        world.set(IVec3::ZERO, Block::Stone);
        assert_eq!(build(&world, IVec3::ZERO).len(), 36);
        world.set(IVec3::NEG_X, Block::Stone);
        for key in [IVec3::ZERO, IVec3::NEG_X] {
            assert_eq!(build(&world, key).len(), 30);
        }
    }
}
