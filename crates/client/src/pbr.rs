//! Optical properties are shared by all shapes and orientations of a material.
//! Colors and surface detail come from the procedural patterns or tile atlas.
use crate::texture;
use voxel42_world::Block;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Material {
    pub roughness: f32,
    pub metallic: f32,
    // Specular reflectance at normal incidence for a dielectric.
    pub f0: f32,
    pub relief: f32,
    pub variation: f32,
    // The light solver uses the same RGB levels as the emissive surface.
    pub emission: [u8; 3],
}

const fn dielectric(roughness: f32, f0: f32, relief: f32, variation: f32) -> Material {
    Material {
        roughness,
        metallic: 0.,
        f0,
        relief,
        variation,
        emission: [0; 3],
    }
}

pub const fn get(block: Block) -> Material {
    match block.material() {
        Block::WATER => dielectric(0.085, 0.020, 0., 0.),
        Block::AIR => dielectric(1., 0., 0., 0.),
        Block::GRASS => dielectric(0.95, 0.022, 0.12, 0.05),
        Block::STONE => dielectric(0.65, 0.048, 0.23, 0.14),
        Block::WOOD => dielectric(0.75, 0.040, 0.17, 0.13),
        Block::AMBER | Block::RED => dielectric(0.62, 0.035, 0.14, 0.08),
        Block::CRYSTAL => Material {
            emission: [8, 15, 13],
            ..dielectric(0.08, 0.075, 0.20, 0.04)
        },
        Block::BRICK => dielectric(0.79, 0.038, 0.32, 0.09),
        Block::SOIL => dielectric(0.96, 0.025, 0.16, 0.04),
        // Dry tips stay matte. Damp hollows catch a broader sky reflection.
        Block::MOSS => dielectric(0.90, 0.023, 0.14, 0.48),
        Block::SAND => dielectric(0.86, 0.038, 0.12, 0.09),
        Block::SNOW => dielectric(0.79, 0.022, 0.09, 0.47),
        Block::DRY_GRASS => dielectric(0.94, 0.025, 0.14, 0.06),
        Block::MUD => dielectric(0.53, 0.030, 0.19, 0.32),
        Block::NEEDLES => dielectric(0.73, 0.034, 0.21, 0.10),
        Block::LEAVES => dielectric(0.49, 0.039, 0.23, 0.14),
        Block::CACTUS => dielectric(0.58, 0.036, 0.36, 0.12),
        Block::ACACIA => dielectric(0.78, 0.032, 0.17, 0.08),
        Block::SANDSTONE => dielectric(0.83, 0.041, 0.20, 0.10),
        Block::FLOWER => dielectric(0.68, 0.030, 0., 0.),
        Block::MUSHROOM => dielectric(0.56, 0.037, 0., 0.),
        Block::BUSH => dielectric(0.61, 0.035, 0., 0.),
        Block::CROP | Block::LONG_GRASS => dielectric(0.89, 0.024, 0., 0.),
        // Unknown material IDs use the same fallback as texture::atlas_row.
        _ => get(Block::STONE),
    }
}

/// One pair of vec4 uniforms per texture row. The same row index drives
/// albedo and reflectance, even for the four growth stages of a plant.
pub fn table(crystal_lighting: bool) -> [[[f32; 4]; 2]; texture::ROWS] {
    std::array::from_fn(|row| {
        let block = if row == 0 {
            Block::AIR
        } else if row < Block::MATERIAL_COUNT {
            Block::SOLIDS[row - 1]
        } else if row == texture::WATER_ROW {
            Block::WATER
        } else {
            Block::PLANTS[(row - Block::MATERIAL_COUNT) % Block::PLANTS.len()]
        };
        let m = get(block);
        let emission = if crystal_lighting { m.emission } else { [0; 3] };
        let [r, g, b] = emission.map(|n| f32::from(n) / 15.);
        [
            [m.roughness, m.metallic, m.f0, m.relief],
            [r, g, b, m.variation],
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::Shape;

    #[test]
    fn registry_matches_the_gpu_layout_and_every_texture_row() {
        let gpu = table(true);
        assert_eq!(table(false)[Block::CRYSTAL.id() as usize][1][..3], [0.; 3]);
        let module = naga::front::wgsl::parse_str(crate::WORLD_SHADER).unwrap();
        let binding = module
            .global_variables
            .iter()
            .find_map(|(_, v)| {
                (v.binding
                    == Some(naga::ResourceBinding {
                        group: 0,
                        binding: 3,
                    }))
                .then_some(v)
            })
            .unwrap();
        let naga::TypeInner::Array {
            size: naga::ArraySize::Constant(count),
            stride,
            ..
        } = module.types[binding.ty].inner
        else {
            panic!("Expected a fixed-size material table")
        };
        assert_eq!(count.get() as usize, texture::ROWS);
        assert_eq!(stride as usize, size_of_val(&gpu[0]));
        for id in 0..Block::COUNT as u16 {
            let b = Block::new(id, 0, 0).unwrap();
            let m = get(b);
            assert_eq!(m, get(b.material()));
            for stage in 0..=if b.is_plant() { 3 } else { 0 } {
                let staged = Block::new(id, stage, 0).unwrap();
                let [params, emission] = gpu[texture::atlas_row(staged) as usize];
                assert_eq!(params, [m.roughness, m.metallic, m.f0, m.relief]);
                assert_eq!(emission[..3], m.emission.map(|n| f32::from(n) / 15.));
                assert_eq!(emission[3], m.variation);
                assert!(
                    params
                        .into_iter()
                        .chain(emission)
                        .all(|n| (0.0..=1.0).contains(&n))
                );
                assert!(m.roughness > 0.);
                assert_eq!(m.roughness, get(staged).roughness);
            }
        }
        assert_eq!(get(Block::new(u16::MAX, 0, 0).unwrap()), get(Block::STONE));
    }

    #[test]
    fn finishes_follow_shape_and_rotation_without_changing_packed_blocks() {
        assert!(get(Block::GRASS).roughness > get(Block::WOOD).roughness);
        assert!(get(Block::WOOD).roughness > get(Block::STONE).roughness);
        assert!(get(Block::STONE).roughness > get(Block::CRYSTAL).roughness);
        assert_eq!(get(Block::CRYSTAL).emission, [8, 15, 13]);
        for material in Block::SOLIDS {
            for shape in Shape::ALL {
                for orientation in 0..24 {
                    if let Some(b) = Block::shaped(material.id(), 31, orientation, shape) {
                        assert_eq!(get(b), get(material));
                        assert_eq!(texture::atlas_row(b), texture::atlas_row(material));
                    }
                }
            }
        }
    }
}
