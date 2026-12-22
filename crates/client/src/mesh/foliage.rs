//! Shared plant geometry. A resident chunk records four bytes per plant,
//! irrespective of the number of triangles in the nearby model.
use super::{
    CORNERS, NORMALS, Vertex, plant, texture,
    view::{Bounds, View},
};
use glam::{IVec3, Vec3, vec3};
use voxel42_world::Block;

mod fringe;
mod sprig;
mod turf;

pub(super) use fringe::decorate;

const CUTOUT: i8 = 26;
const DRY_CUTOUT: i8 = 28;
const APPEARANCES: usize = Block::PLANTS.len() + plant::VARIANTS.len();
const GARDEN: usize = 4 * APPEARANCES;
const TURF: usize = GARDEN + sprig::COUNT + fringe::COUNT;
const _: () = assert!(TURF + turf::COUNT <= u8::MAX as usize + 1);
const _: () = assert!(voxel42_world::SIDE == 16);
const LODS: usize = 3;
const NEAR: f32 = 10.;
const MEDIUM: f32 = 28.;

#[derive(Clone, Copy)]
pub struct Plant {
    // Sixteenths of a block. Surface details root just inside their
    // solid cell, so flooring this position always gives the owner. Turf
    // uses the fractional XZ bits for the four heights of the patch.
    local: [u8; 3],
    variant: u8,
}

impl Plant {
    pub fn new(local: IVec3, b: Block, ground: Block) -> Self {
        let appearance = plant::VARIANTS
            .iter()
            .position(|&pair| pair == (b.kind(), ground.kind()))
            .map_or(usize::from(b.id() - Block::FLOWER.id()), |i| {
                Block::PLANTS.len() + i
            });
        let variant = b.state() as usize * APPEARANCES + appearance;
        Self {
            local: local.to_array().map(|n| (n * 16) as u8),
            variant: variant as u8,
        }
    }

    pub fn is_turf(self) -> bool {
        usize::from(self.variant) >= TURF
    }

    pub fn offset(self) -> Vec3 {
        Vec3::from_array(self.local.map(f32::from)) / 16.
    }

    /// Return the model, camera-relative origin and local light sample.
    /// A detail can reach into an adjacent chunk, but its anchor and its
    /// one-cell lighting margin belong to the chunk containing the solid.
    pub fn visible(self, view: &View, base: Vec3, eye: Vec3) -> Option<(usize, Vec3, IVec3)> {
        let variant = usize::from(self.variant);
        if self.is_turf() {
            return self.visible_turf(view, base, eye);
        }
        let local = self.offset();
        let p = base + local;
        let mut light = local.as_ivec3();
        let (corner, model) = if variant < GARDEN {
            (p, self.model((p + 0.5 - eye).length_squared()))
        } else {
            if (p - eye).length_squared() >= sprig::RANGE * sprig::RANGE {
                return None;
            }
            let i = variant - GARDEN;
            light += if i < sprig::COUNT {
                NORMALS[i % NORMALS.len()]
            } else {
                fringe::normal(i - sprig::COUNT)
            };
            (p - 0.5, GARDEN * LODS + i)
        };
        view.visible_at(Bounds::cube(1.), corner)?;
        Some((model, p, light))
    }

    /// The entire instance changes detail together. Camera movement never
    /// invalidates chunk meshes or changes the cell used by the raycaster.
    pub(super) fn model(self, distance_sq: f32) -> usize {
        let level = if distance_sq < NEAR * NEAR {
            0
        } else if distance_sq < MEDIUM * MEDIUM {
            1
        } else {
            2
        };
        usize::from(self.variant) * LODS + level
    }
}

pub fn models() -> impl Iterator<Item = Vec<Vertex>> {
    garden_models()
        .chain(sprig::models())
        .chain(fringe::models())
        .chain(turf::models())
}

fn garden_models() -> impl Iterator<Item = Vec<Vertex>> {
    (0..=3).flat_map(|stage| {
        plant::appearances().flat_map(move |(species, ground)| {
            let b = Block::new(species.id(), stage, 0).unwrap();
            [
                plant::build(b, ground, false),
                plant::build(b, ground, true),
                cutout(b, ground),
            ]
            .map(|mut vertices| {
                // Fixed-point bend at the tip, scaled to the current height.
                // Keep the cap still and limit flower rotation to show the bloom.
                let (bend, turn) = match species {
                    Block::LONG_GRASS if ground == Block::MUD => (25., 3142),
                    Block::LONG_GRASS => (44., 3142),
                    Block::CROP => (29., 3142),
                    Block::FLOWER => (15., 730),
                    Block::BUSH => (9., 3142),
                    _ => (0., 3142),
                };
                let motion = [(bend / b.plant_height()) as i16, turn];
                for v in &mut vertices {
                    v.grain = motion;
                }
                vertices
            })
        })
    })
}

// Crossed upright cutouts give a full silhouette at ground level. A third
// slice through the flower, cap or leaves keeps it visible from overhead.
// All vertices stay inside the same cell and hit box used for harvesting.
fn cutout(block: Block, ground: Block) -> Vec<Vertex> {
    let mut vertices = Vec::with_capacity(12);
    let center = vec3(0.5, 0., 0.5);
    let r = block.plant_radius();
    let h = block.plant_height();
    let row = texture::atlas_row(block);
    let (mapping, tint) = match (block.kind(), ground) {
        (Block::LONG_GRASS, Block::MUD) => (CUTOUT, vec3(0.76, 0.94, 1.14)),
        (Block::LONG_GRASS, Block::DRY_GRASS) => (DRY_CUTOUT, vec3(1.19, 0.95, 0.85)),
        (Block::BUSH, Block::DRY_GRASS) => (DRY_CUTOUT, vec3(0.86, 0.87, 0.82)),
        _ => (CUTOUT, Vec3::ONE),
    };
    let mut slice = |column, offset: Vec3, u: Vec3, v: Vec3, light| {
        vertices.extend(CORNERS.map(|(i, j)| {
            // Sum local offsets first. Subtracting a half-height from a
            // rounded position can put stem bases one ULP below the cell.
            let delta = offset + u * i as f32 + v * j as f32;
            Vertex::new(
                center + delta,
                [(i > 0) as i8, (j < 0) as i8, mapping * 4 + column, row],
                light * tint,
            )
        }));
    };
    let rise = Vec3::Y * (h * 0.5);
    for (column, axis, shade) in [(0, Vec3::X, 1.), (2, Vec3::Z, 0.92)] {
        slice(column, rise, axis * r, rise, vec3(1.05, 1., 0.96) * shade);
    }
    let (width, height) = match (block.kind(), block.state()) {
        (Block::FLOWER, 3) => (0.82, 0.77),
        (Block::MUSHROOM, _) => (1., 0.76),
        (Block::BUSH, 1..=3) => (1., 0.64),
        (Block::CROP | Block::LONG_GRASS, 1..=3) => (0.95, 0.72),
        _ => (0.65, 0.61),
    };
    slice(
        1,
        Vec3::Y * (h * height),
        Vec3::X * (r * width),
        Vec3::NEG_Z * (r * width),
        Vec3::ONE,
    );
    vertices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::MAX_QUADS;
    use voxel42_world::SIDE;

    #[test]
    fn all_stages_choose_distinct_cached_models_and_bounded_cutouts() {
        assert_eq!(size_of::<Plant>(), 4);
        let cache: Vec<_> = garden_models().collect();
        assert_eq!(cache.len(), 4 * APPEARANCES * LODS);
        let mut seen = std::collections::HashSet::new();
        for (kind, ground) in plant::appearances() {
            for stage in 0..=3 {
                let b = Block::new(kind.id(), stage, 0).unwrap();
                let instance = Plant::new(IVec3::new(15, 0, 9), b, ground);
                assert_eq!(instance.offset(), vec3(15., 0., 9.));
                let far = if ground == Block::DRY_GRASS {
                    DRY_CUTOUT
                } else {
                    CUTOUT
                };
                for (d, mapping) in [(0., 27), (NEAR, 27), (MEDIUM, far)] {
                    let i = instance.model(d * d);
                    assert!(seen.insert(i));
                    let vertices = &cache[i];
                    assert!(!vertices.is_empty() && vertices.len() % 4 == 0);
                    assert!(vertices.len() / 4 <= MAX_QUADS as usize * SIDE.pow(3) as usize);
                    for v in vertices {
                        assert_eq!(v.material[2] / 4, mapping);
                        assert_eq!(v.material[3], texture::atlas_row(b));
                        let pos = Vec3::from_array(v.position);
                        assert_eq!(pos.floor(), Vec3::ZERO);
                        let local = pos - vec3(0.5, 0., 0.5);
                        assert!(local.x.abs().max(local.z.abs()) <= b.plant_radius() + 1e-5);
                        assert!(local.y <= b.plant_height() + 1e-5);
                    }
                }
                assert_eq!(cache[instance.model(1e6)].len(), 12);
                if ground == Block::DRY_GRASS && kind == Block::LONG_GRASS {
                    // The shader lifts the red channel to green before
                    // applying this warm tint, even at the farthest LOD.
                    for v in &cache[instance.model(1e6)] {
                        let [r, g, b, _] = v.light;
                        assert!(r > g && g > b);
                    }
                }
                assert_eq!(instance.model(9.99 * 9.99), instance.model(0.));
                assert_eq!(instance.model(27.99 * 27.99), instance.model(100.));
            }
        }
        assert_eq!(seen.len(), cache.len());
    }
}
