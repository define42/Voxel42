//! Emit just the boundary between air and water. Shared faces between
//! different levels need only the exposed vertical strip.
use super::{NORMALS, Neighbors, Vertex};
use crate::lighting::LightMap;
use glam::{IVec3, Vec3};
use voxel42_world::{Block, Shape};

impl Neighbors<'_> {
    fn level(&self, cell: IVec3, b: Block) -> f32 {
        if self.get(cell + IVec3::Y).is_water() {
            1.
        } else {
            b.water_height()
        }
    }

    pub(super) fn liquid(
        &self,
        vertices: &mut Vec<Vertex>,
        lights: &LightMap,
        cell: IVec3,
        b: Block,
    ) {
        let height = self.level(cell, b);
        let light = lights.get(cell);
        let center = cell.as_vec3() + 0.5;
        let mut banks = 0;
        for (i, d) in [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z]
            .into_iter()
            .enumerate()
        {
            if self.get(cell + d).is_solid() {
                banks |= 1 << i;
            }
        }
        for (i, normal) in NORMALS.into_iter().enumerate() {
            let neighbor = self.get(cell + normal);
            if neighbor.is_solid()
                && neighbor.shape() == Shape::Cube
                && (normal.y != 1 || height == 1.)
            {
                continue;
            }
            let mut bottom = 0.;
            if neighbor.is_water() {
                if normal.y != 0 {
                    continue;
                }
                bottom = self.level(cell + normal, neighbor);
                if bottom >= height {
                    continue;
                }
            }
            let n = normal.as_vec3();
            let v = if normal.y != 0 { Vec3::NEG_Z } else { Vec3::Y };
            let u = v.cross(n);
            for (s, t) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                let corner = (n + u * (2 * s - 1) as f32 + v * (2 * t - 1) as f32) * 0.5;
                let mut p = center + corner;
                p.y = cell.y as f32 + if corner.y < 0. { bottom } else { height };
                let mut vertex = Vertex::new(p, [s, t, i as i8, -4], light.rgb());
                vertex.set_visibility([light.sky(), b.state()]);
                vertex.grain = [banks, 0];
                // Store the integer corner flags independently of the surface
                // height. The water tool highlights one complete source cell.
                vertex.light[3] = u8::from(corner.x > 0.)
                    | (u8::from(p.y == cell.y as f32 + 1.) << 1)
                    | (u8::from(corner.z > 0.) << 2);
                vertices.push(vertex);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lighting::Light, mesh::build_chunk};
    use glam::{I64Vec3, i64vec3};
    use voxel42_world::{SIDE, World};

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
}
