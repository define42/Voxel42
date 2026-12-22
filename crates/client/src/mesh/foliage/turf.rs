//! Short grass is part of an exposed turf surface. One instance covers
//! a block, including its folds, without occupying the cell above it.
use super::{Bounds, GARDEN, LODS, Plant, TURF, Vertex, View, sprig, texture};
use glam::{IVec3, Vec3, vec3};
use voxel42_world::{Block, noise};

const KINDS: [Block; 2] = [Block::GRASS, Block::DRY_GRASS];
pub(super) const COUNT: usize = KINDS.len();
const MAPPING: i8 = 31;
const THIN_OUT: f32 = 8.;

impl Plant {
    pub(in crate::mesh) fn turf(local: IVec3, b: Block) -> Self {
        // The three fractional nibbles carry the oriented surface and its
        // grid size without increasing the 16-byte instance upload.
        let code = crate::reflections::profile(b);
        let mut cell = local.to_array().map(|n| (n * 16) as u8);
        cell[0] |= code & 15;
        cell[2] |= code >> 4;
        cell[1] |= b.shape().subdivisions() as u8;
        Self {
            local: cell,
            variant: TURF as u8 + u8::from(b.material() == Block::DRY_GRASS),
        }
    }

    pub(super) fn visible_turf(
        self,
        view: &View,
        base: Vec3,
        eye: Vec3,
    ) -> Option<(usize, Vec3, IVec3)> {
        let local = self.offset();
        let cell = base + local.floor();
        let distance = (cell + vec3(0.5, 0.75, 0.5) - eye).length_squared();
        if distance >= sprig::RANGE * sprig::RANGE {
            return None;
        }
        // Include uphill tips and blades bent across a block edge.
        view.visible_at(Bounds::cube(1.8), cell - vec3(0.4, 0.15, 0.4))?;
        let kind = usize::from(self.variant) - TURF;
        let level = usize::from(distance >= THIN_OUT * THIN_OUT);
        let index = GARDEN * LODS + sprig::COUNT + super::fringe::COUNT + 2 * kind + level;
        Some((index, base + local, local.as_ivec3() + IVec3::Y))
    }
}

pub(super) fn models() -> impl Iterator<Item = Vec<Vertex>> {
    KINDS
        .into_iter()
        .flat_map(|b| [patch(b, true), patch(b, false)])
}

// Scatter loose patches of blades over the turf. The shader shifts
// the distribution per cell, bends each tip and anchors it to the terrain.
fn patch(b: Block, close: bool) -> Vec<Vertex> {
    let dry = b == Block::DRY_GRASS;
    let row = texture::atlas_row(b);
    let mut out = Vec::new();
    for i in 0..20 {
        let sample = |j| {
            let n = noise(glam::i64vec3(i, j, 17));
            (n & 65535) as f32 / 65535.
        };
        let center = [
            ((i % 5) as f32 + 0.08 + 0.84 * sample(1)) / 5.,
            ((i / 5) as f32 + 0.08 + 0.84 * sample(2)) / 4.,
        ];
        let height = (0.115 + 0.102 * sample(3)) * if dry { 1.11 } else { 1. };
        for j in 0..if close { 5 } else { 2 } {
            let root = [
                center[0] + 0.18 * (sample(j + 25) - 0.5),
                center[1] + 0.18 * (sample(j + 30) - 0.5),
            ]
            .map(|v| (v * 4096.).round() as i16);
            let angle = sample(4) * std::f32::consts::TAU + j as f32 * 2.4;
            let (s, c) = angle.sin_cos();
            let dir = vec3(c, 0., s);
            let side = vec3(-s, 0., c);
            let h = height * (1. - 0.10 * j as f32) * (0.82 + 0.26 * sample(j + 5));
            let lean = h * (0.29 + 0.14 * j as f32 + 0.31 * sample(j + 10));
            let width = 0.008 + 0.005 * sample(j + 15);
            let sun = sample(j + 20);
            let (base, mid, tip) = if dry {
                (
                    vec3(0.59, 0.42, 0.12),
                    vec3(0.91, 0.72, 0.32),
                    vec3(1.08, 0.96, 0.57),
                )
            } else {
                (
                    vec3(0.14, 0.51, 0.26),
                    vec3(0.36, 0.77, 0.36),
                    vec3(0.70, 0.98, 0.44),
                )
            };
            let mut vertex = |p, color: Vec3| {
                let mut v = Vertex::new(
                    p,
                    [0, 0, MAPPING * 4 + i8::from(j >= 2), row],
                    color * (0.85 + 0.25 * sun),
                );
                v.grain = root;
                out.push(v);
            };
            // Slight twist across the knee. Sink the base beneath the
            // steepest slope by the blade's half-width.
            let a = Vec3::NEG_Y * 0.015;
            let edge = (side + 0.28 * dir) * width;
            let knee = dir * (0.37 * lean) + Vec3::Y * (0.61 * h);
            let fold = side * (0.67 * width);
            let end = dir * lean + Vec3::Y * h;
            // These taller stems survive the transition at eight blocks.
            // A single folded quad keeps their silhouette identical there.
            if j < 2 {
                vertex(knee - edge, mid);
                vertex(a, base);
                vertex(knee + edge, mid);
                vertex(end, tip);
                continue;
            }
            vertex(a - edge, base);
            vertex(a + edge, base);
            vertex(knee + fold, mid);
            vertex(knee - fold, mid);
            vertex(knee - fold, mid);
            vertex(knee + fold, mid);
            vertex(end + fold * 0.04, tip);
            vertex(end - fold * 0.04, tip);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lighting::{Light, LightMap},
        mesh::{build_chunk, foliage},
    };
    use glam::{I64Vec3, Mat4, i64vec3};
    use voxel42_world::{Shape, World, player::Position};

    #[test]
    fn short_grass_filter_keeps_garden_plants() {
        for kind in KINDS {
            assert!(Plant::turf(IVec3::ZERO, kind).is_turf());
        }
        for (species, ground) in crate::mesh::plant::appearances() {
            assert!(!Plant::new(IVec3::ZERO, species, ground).is_turf());
        }
    }

    #[test]
    fn corner_codes_follow_every_upright_fold_across_negative_coordinates() {
        let local = IVec3::splat(15);
        for b in KINDS {
            for shape in Shape::ALL {
                for facing in [0, 4, 8, 12] {
                    let block = Block::shaped(b.id(), 0, facing, shape).unwrap();
                    let patch = Plant::turf(local, block);
                    let origin = patch.offset() - 16.;
                    assert_eq!(origin.floor(), Vec3::NEG_ONE);
                    // Decode the exact fractional coordinates sent to the GPU.
                    let parts = ((origin - origin.floor()) * 16.).as_uvec3();
                    let code = parts.x | (parts.z << 4);
                    assert_eq!(code as u8, crate::reflections::profile(block));
                    assert_eq!(parts.y as usize, shape.subdivisions());
                }
            }
        }
    }

    #[test]
    fn grass_uses_the_light_above_and_keeps_the_same_stems_at_distance() {
        let eye = Position::new(I64Vec3::ZERO, Vec3::ZERO);
        let view = View::new(eye, Mat4::perspective_rh(1.2, 1.5, 0.04, 100.), 32.);
        let models = foliage::models().collect::<Vec<_>>();
        let cell = IVec3::splat(15);
        for kind in KINDS {
            let patch = Plant::turf(cell, kind);
            let visible = |d: f32| {
                let base = -cell.as_vec3() - Vec3::Z * d;
                patch.visible(&view, base, vec3(0.5, 0.75, 0.5))
            };
            let (near, origin, sample) = visible(3.).unwrap();
            assert_eq!(origin.floor(), Vec3::NEG_Z * 3.);
            assert_eq!(sample, cell + IVec3::Y);
            let (mid, _, _) = visible(THIN_OUT).unwrap();
            assert_eq!(visible(17.99).unwrap().0, mid);
            assert!(visible(sprig::RANGE).is_none());
            assert!(visible(-3.).is_none());
            let full = &models[near];
            let thin = &models[mid];
            assert!(!thin.is_empty() && thin.len() < full.len());
            assert!(
                full.iter()
                    .all(|v| v.material[2] / 4 == MAPPING
                        && v.material[3] == texture::atlas_row(kind))
            );
            let retained = full
                .iter()
                .copied()
                .filter(|v| v.face() == 0)
                .collect::<Vec<_>>();
            assert_eq!(
                bytemuck::cast_slice::<Vertex, u8>(&retained),
                bytemuck::cast_slice::<Vertex, u8>(thin)
            );
        }
    }

    #[test]
    fn covering_or_flooding_turf_removes_the_blades_across_chunk_edges() {
        let mut world = World::default();
        let lights = LightMap::uniform(Light::SKY);
        let count = |world: &World| build_chunk(world, I64Vec3::ZERO, &lights).1.len();
        let p = i64vec3(15, 15, 15);
        for kind in KINDS {
            world.set(p, kind);
            assert_eq!(count(&world), 1);
            let above = p + I64Vec3::Y;
            for block in [Block::STONE, Block::WATER] {
                world.set(above, block);
                assert_eq!(count(&world), 0);
            }
            world.set(above, Block::LONG_GRASS);
            assert_eq!(count(&world), 1);
            world.set(above, Block::AIR);
            world.set(p, kind.with_shape(Shape::Ramp).unwrap());
            assert_eq!(count(&world), 1);
            world.set(p + I64Vec3::Z, Block::WATER);
            assert_eq!(count(&world), 0);
            world.set(p + I64Vec3::Z, Block::AIR);
            assert_eq!(count(&world), 1);
            world.set(p, Block::AIR);
            assert_eq!(count(&world), 0);
        }
    }
}
