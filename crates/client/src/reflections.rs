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

fn pack(block: Block, light: Light) -> [u8; 4] {
    if !block.is_solid() {
        let [sky, r, g, b] = light.levels();
        return [0, 0, sky | (r << 4), g | (b << 4)];
    }
    let row = texture::atlas_row(block) as u8;
    if block.shape() == Shape::Cube {
        return [row, 0, 0, 0];
    }
    // Corner heights are half-block units in NW, NE, SE, SW order.
    let boundary = block.bounds_at_corners()[usize::from(!block.inverted())];
    let [a, b, c, d] = boundary.map(|height| (height * 2.) as u8);
    [
        row | (u8::from(block.inverted()) << 7),
        a | b << 2 | c << 4 | d << 6,
        0,
        0,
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
    fn plants_are_transparent_and_every_slope_preserves_its_material_and_boundary() {
        assert_eq!(pack(Block::FLOWER, Light::SKY), [0, 0, 15, 0]);
        for material in 1..Block::MATERIAL_COUNT {
            for shape in Shape::ALL.into_iter().skip(1) {
                let id = texture::solid_at(material).with_shape(shape).unwrap().id();
                for pose in 0..24 {
                    let Some(block) = Block::new(id, 0, pose) else {
                        continue;
                    };
                    let [row, heights, ..] = pack(block, Light::DARK);
                    assert_eq!(row & 127, material as u8);
                    assert_eq!(row >= 128, block.inverted());
                    assert_ne!(heights, 0);
                    assert_eq!(
                        [0, 2, 4, 6].map(|s| f32::from((heights >> s) & 3u8) * 0.5),
                        block.bounds_at_corners()[usize::from(!block.inverted())]
                    );
                }
            }
        }
    }
}
