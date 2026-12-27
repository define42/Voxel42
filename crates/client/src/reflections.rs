//! A camera-local voxel field for ray traversal in the world shader. Flatten
//! X,Z,Y into a 2D texture to use the same path on WebGL 2 and WebGPU.
use crate::{
    lighting::{Light, Lighting},
    texture,
};
use glam::{I64Vec2, I64Vec3, Vec3, i64vec3};
use voxel42_world::{Block, SIDE, Shape, World, chunk_of};

pub const EDGE: u32 = 32;
const SIZE: i64 = EDGE as i64;

/// A byte addresses an oriented surface. Inversion is independent of
/// thickness, so upright and hanging pieces can share the same samples.
pub fn profile(block: Block) -> u8 {
    if block.shape() == Shape::Cube {
        0
    } else {
        ((block.shape() as u8) << 2) | (block.orientation() / 4)
    }
}

/// Bake the same triangles used for collisions into the unused end of the
/// GPU tile atlas. One RGBA texel per grid square gives both ray traversal
/// and grass roots all four heights with a single texture load. Icon images
/// returned to the browser still contain just the original material tiles.
pub fn profile_atlas() -> Vec<u8> {
    const WIDTH: usize = 3 * texture::SIZE;
    const GRID: usize = 8;
    const PER_ROW: usize = WIDTH / GRID;
    let mut atlas = texture::atlas();
    let start = atlas.len();
    let rows = (Shape::ALL.len() * 4).div_ceil(PER_ROW) * GRID;
    atlas.resize(start + rows * WIDTH * 4, 0);
    for shape in Shape::ALL {
        let n = shape.subdivisions();
        assert!(n <= GRID);
        for facing in 0..4 {
            let b = Block::shaped(Block::STONE.id(), 0, facing * 4, shape).unwrap();
            let index = usize::from(profile(b));
            let x = index % PER_ROW * GRID;
            let z = index / PER_ROW * GRID;
            b.for_each_triangle(n, |tri| {
                let [a, b, c] = tri;
                let origin = a.min(b).min(c);
                let u = (origin.x * n as f32) as usize;
                let v = (origin.z * n as f32) as usize;
                let pixel = start + ((v + z) * WIDTH + u + x) * 4;
                // NW, NE, SE, SW order, with the diagonal in the high
                // bit of NW. The 120 scale represents eighths exactly.
                for p in tri {
                    let i = match (p.x > origin.x, p.z > origin.z) {
                        (false, false) => 0,
                        (true, false) => 1,
                        (true, true) => 2,
                        (false, true) => 3,
                    };
                    atlas[pixel + i] |= (120. * p.y).round() as u8;
                }
                if (a.x - c.x) * (a.z - c.z) > 0. {
                    atlas[pixel] |= 128;
                }
            });
        }
    }
    atlas
}

fn pack(block: Block, light: Light) -> [u8; 4] {
    if !block.is_solid() {
        let [sky, r, g, b] = light.levels();
        return [0, 0, sky | (r << 4), g | (b << 4)];
    }
    [
        texture::atlas_row(block) as u8 | (u8::from(block.inverted()) << 7),
        profile(block),
        block.shape().subdivisions() as u8,
        // The height profile only encodes yaw. Atlas UVs need all 24 poses.
        block.orientation(),
    ]
}

#[derive(Default)]
pub struct Field {
    origin: Option<I64Vec3>,
    pixels: Vec<[u8; 4]>,
}

impl Field {
    pub fn invalidate(&mut self) {
        self.origin = None;
    }

    pub fn column_changed(&mut self, column: I64Vec2) {
        if let Some(origin) = self.origin {
            let base = I64Vec2::new(origin.x, origin.z);
            let side = I64Vec2::splat(SIDE);
            if column.cmpge(base.div_euclid(side)).all()
                && column.cmple((base + SIZE - 1).div_euclid(side)).all()
            {
                self.invalidate();
            }
        }
    }

    /// The volume moves in four-block steps. Its edges are outside the
    /// shader's fade distance, so a rebase doesn't pop into view.
    pub fn update(
        &mut self,
        world: &World,
        lighting: &Lighting,
        eye: I64Vec3,
    ) -> (Vec3, Option<&[u8]>) {
        let origin = eye.div_euclid(I64Vec3::splat(4)) * 4 - (SIZE / 2 - 2);
        let offset = (eye - origin).as_vec3();
        if self.origin == Some(origin) {
            return (offset, None);
        }
        self.origin = Some(origin);
        let end = origin + SIZE;
        let lo = chunk_of(origin);
        let hi = chunk_of(end - 1);
        self.pixels.resize((EDGE as usize).pow(3), [0; 4]);
        for ky in lo.y..=hi.y {
            for kz in lo.z..=hi.z {
                for kx in lo.x..=hi.x {
                    let key = i64vec3(kx, ky, kz);
                    let base = key * SIDE;
                    let blocks = world.chunk_blocks(key);
                    let lights = lighting.cached(key);
                    let start = base.max(origin) - base;
                    let stop = (base + SIDE).min(end) - base;
                    for y in start.y..stop.y {
                        for z in start.z..stop.z {
                            let p = base - origin + i64vec3(start.x, y, z);
                            let dst = (p.x + SIZE * (p.z + SIZE * p.y)) as usize;
                            let row = &mut self.pixels[dst..dst + (stop.x - start.x) as usize];
                            if blocks.is_none() && lights.is_none() {
                                row.fill(pack(Block::AIR, Light::SKY));
                                continue;
                            }
                            for (x, pixel) in (start.x..stop.x).zip(row) {
                                let index = (x + SIDE * (z + SIDE * y)) as usize;
                                let block = blocks.map_or(Block::AIR, |b| b[index]);
                                let light = lights
                                    .map_or(Light::SKY, |map| map.get(i64vec3(x, y, z).as_ivec3()));
                                *pixel = pack(block, light);
                            }
                        }
                    }
                }
            }
        }
        (offset, Some(bytemuck::cast_slice(&self.pixels)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::HORIZONTAL_LIMIT;

    #[test]
    fn volume_tracks_edits_and_rebases_at_the_horizontal_limits() {
        for x in [-HORIZONTAL_LIMIT + 20, -1, 0, HORIZONTAL_LIMIT - 20] {
            let mut field = Field::default();
            let lights = Lighting::default();
            let mut world = World::default();
            let eye = i64vec3(x, 15, -16);
            let post = eye + i64vec3(1, 1, -1);
            world.set(post, Block::WOOD);
            let (offset, data) = field.update(&world, &lights, eye);
            let [a, b, c] = (offset.as_ivec3() + (post - eye).as_ivec3()).to_array();
            let index = 4 * (a + 32 * (c + 32 * b)) as usize;
            assert_eq!(data.unwrap()[index], Block::WOOD.id() as u8);
            field.column_changed(I64Vec2::splat(500));
            assert!(field.update(&world, &lights, eye).1.is_none());
            world.set(post, Block::AIR);
            let chunk = chunk_of(post);
            field.column_changed(I64Vec2::new(chunk.x, chunk.z));
            assert_eq!(field.update(&world, &lights, eye).1.unwrap()[index], 0);
            assert!(field.update(&world, &lights, eye + 4).1.is_some());
            field.invalidate();
            assert!(field.update(&world, &lights, eye + 4).1.is_some());
        }
    }

    #[test]
    fn reflected_cubes_keep_all_texture_orientations_without_a_height_profile() {
        for pose in 0..24 {
            let block = Block::GRASS.with_orientation(pose).unwrap();
            let [row, code, _, orientation] = pack(block, Light::SKY);
            assert_eq!(row, texture::atlas_row(Block::GRASS) as u8);
            assert_eq!(code, 0);
            assert_eq!(orientation, pose);
        }
    }

    #[test]
    fn plants_are_transparent_and_every_slope_preserves_its_material_and_boundary() {
        assert_eq!(pack(Block::FLOWER, Light::SKY), [0, 0, 15, 0]);
        for material in Block::SOLIDS {
            for shape in Shape::ALL.into_iter().skip(1) {
                for pose in 0..24 {
                    let Some(block) = Block::shaped(material.id(), 0, pose, shape) else {
                        continue;
                    };
                    let [row, code, steps, orientation] = pack(block, Light::DARK);
                    assert_eq!(orientation, pose);
                    assert_eq!(row & 127, texture::atlas_row(material) as u8);
                    assert_eq!(row >= 128, block.inverted());
                    assert_eq!(code >> 2, shape as u8);
                    assert_eq!(code & 3, pose / 4);
                    assert_eq!(steps as usize, shape.subdivisions());
                }
            }
        }
    }

    #[test]
    fn gpu_surface_table_tracks_the_actual_mesh_in_every_orientation() {
        let atlas = profile_atlas();
        let base = texture::atlas().len();
        for shape in Shape::ALL {
            for direction in 0..4 {
                let block = Block::shaped(1, 0, direction * 4, shape).unwrap();
                let n = shape.subdivisions();
                let code = usize::from(profile(block));
                for z in 0..n {
                    for x in 0..n {
                        let i = base + 4 * (48 * (code / 6 * 8 + z) + (code % 6 * 8 + x));
                        let [a, b, c, d] = atlas[i..i + 4]
                            .try_into()
                            .map(|t: [u8; 4]| t.map(|h| f32::from(h & 127) / 120.))
                            .unwrap();
                        let nw_se = atlas[i] >= 128;
                        for (u, v) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.), (0.5, 0.5)] {
                            let fold = if nw_se {
                                f32::min(u, v)
                            } else {
                                f32::max(u + v - 1., 0.)
                            };
                            let h = a + (b - a) * u + (d - a) * v + (a - b + c - d) * fold;
                            let actual = block
                                .thickness((x as f32 + u) / n as f32, (z as f32 + v) / n as f32);
                            assert!((actual - h).abs() <= 0.0042, "{shape:?} {actual} vs {h}");
                        }
                    }
                }
            }
        }
    }
}
