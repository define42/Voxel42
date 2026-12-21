//! Small, folded leaves attached to exposed canopy faces. Only the owning
//! solid participates in editing, collision, light propagation and shadows.
use super::{GARDEN, NORMALS, Plant, Vertex, texture};
use glam::{IVec3, Vec3};
use voxel42_world::{Block, Shape};

const SPECIES: [Block; 5] = [
    Block::AMBER,
    Block::RED,
    Block::NEEDLES,
    Block::LEAVES,
    Block::ACACIA,
];
pub(super) const COUNT: usize = SPECIES.len() * NORMALS.len();
// Match the end of the wind shader's distance fade.
pub(super) const RANGE: f32 = 18.;
const MAPPING: i8 = 29;

impl Plant {
    /// Pick at most one sprig per cell. Prefer edges and irregular crowns
    /// over flat walls. The air mask excludes clipped and occupied faces.
    pub(in crate::mesh) fn sprig(local: IVec3, b: Block, air: u8, seed: u32) -> Option<Self> {
        let faces = air.count_ones();
        let sparse = faces == 1 && b.shape() == Shape::Cube;
        if faces == 0 || (sparse && seed & 3 != 0) || (faces < 4 && seed & 3 == 3) {
            return None;
        }
        let species = SPECIES.iter().position(|&s| s == b.material())?;
        // Reserve room on either side of the attachment for the fan of leaves.
        let a = 4 + ((seed >> 8) % 9) as i32;
        let c = 4 + ((seed >> 16) % 9) as i32;
        for i in 0..NORMALS.len() {
            let face = ((seed >> 24) as usize + i) % NORMALS.len();
            if air & (1 << face) == 0 {
                continue;
            }
            let n = NORMALS[face];
            let x = if n.x == 0 { a } else { 8 + n.x * 7 };
            let z = if n.z == 0 { c } else { 8 + n.z * 7 };
            let (u, v) = (x as f32 / 16., z as f32 / 16.);
            // Inset the stem by up to 1/16, using the same folded surface
            // as collision. Thin side faces may have no room for a sprig.
            let low = (b.bottom_height(u, v) * 16.).floor() as i32 + 1;
            let high = (b.surface_height(u, v) * 16.).ceil() as i32 - 1;
            if low > high {
                continue; // No solid thickness at this attachment point.
            }
            let y = match n.y {
                1 => high,
                -1 => low,
                _ if low.max(4) <= high.min(12) => {
                    let y = if n.x == 0 { c } else { a };
                    y.clamp(low, high)
                }
                _ => continue,
            };
            let anchor = local * 16 + IVec3::new(x, y, z);
            return Some(Self {
                local: anchor.to_array().map(|n| n as u8),
                variant: (GARDEN + species * NORMALS.len() + face) as u8,
            });
        }
        None
    }
}

pub(super) fn models() -> impl Iterator<Item = Vec<Vertex>> {
    SPECIES
        .into_iter()
        .flat_map(|b| NORMALS.map(move |n| model(b, n)))
}

fn model(b: Block, normal: IVec3) -> Vec<Vertex> {
    let (leaves, width, reach) = match b {
        Block::NEEDLES => (9, 0.016, 0.196),
        Block::ACACIA => (7, 0.045, 0.163),
        _ => (7, 0.079, 0.213),
    };
    let axis = normal.as_vec3();
    let u = if normal.y == 0 { Vec3::Y } else { Vec3::X };
    let v = axis.cross(u);
    let row = texture::atlas_row(b);
    let turn = normal.dot(IVec3::new(1, 2, 3)) as i16;
    let mut vertices = Vec::with_capacity((leaves + 1) * 8);
    let vertex = |p: Vec3, uv: [i8; 2], stem: bool, light: f32| {
        let mut out = Vertex::new(
            p,
            [0, 0, MAPPING * 4 + i8::from(stem), row],
            Vec3::splat(light),
        );
        out.material[..2].copy_from_slice(&uv);
        // Pin the stem base and keep each blade root on its moving stem.
        let bend = if stem { p.dot(axis) } else { p.length() };
        out.grain = [(bend * 3000.).round() as i16, turn];
        out
    };
    // Two crossed strips give the twig a profile from every side.
    for side in [u, v] {
        let tip = axis * 0.108;
        vertices.extend([
            vertex(-side * 0.011, [0, 0], true, 0.85),
            vertex(side * 0.011, [12, 0], true, 0.85),
            vertex(tip + side * 0.006, [12, 12], true, 1.),
            vertex(tip - side * 0.006, [0, 12], true, 1.),
        ]);
    }

    // Successive blades spiral around the stem. Fold each along its midrib
    // and angle the top leaves outward so a cluster reads from any direction.
    for i in 0..leaves {
        let t = i as f32 / (leaves - 1) as f32;
        let (sin, cos) = (i as f32 * 2.4).sin_cos();
        let radial = u * cos + v * sin;
        let across = axis.cross(radial) * width;
        let root = axis * (0.062 + 0.044 * t);
        let tip = root + radial * (reach * (1. - 0.55 * t * t)) + axis * (0.05 + 0.125 * t);
        let mid = root.lerp(tip, 0.45);
        let ridge = mid + (axis * (1. - t) - radial * t) * (width * 0.42);
        let shade = 0.86 + t * 0.24;
        let a = vertex(root, [6, 0], false, shade * 0.87);
        let b = vertex(tip, [6, 12], false, shade * 1.08);
        let r = vertex(ridge, [6, 5], false, shade * 1.04);
        let left = vertex(mid - across, [0, 5], false, shade);
        let right = vertex(mid + across, [12, 5], false, shade * 0.96);
        vertices.extend([r, a, left, b, r, b, right, a]);
    }
    vertices
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lighting::{Light, LightMap},
        mesh::{build_chunk, foliage, view::View},
    };
    use glam::{I64Vec3, Mat4, i64vec3};
    use voxel42_world::{World, noise, player::Position};

    #[test]
    fn sprigs_use_folded_surfaces_and_adjacent_light_only_while_nearby() {
        let eye = Position::new(I64Vec3::ZERO, Vec3::ZERO);
        let view = View::new(eye, Mat4::perspective_rh(1.2, 1.5, 0.04, 100.), 32.);
        let cache: Vec<_> = foliage::models().collect();
        let mut seen = std::collections::HashSet::new();
        for b in SPECIES {
            for (face, n) in NORMALS.into_iter().enumerate() {
                let cell = IVec3::splat(15);
                let plant = Plant::sprig(cell, b, 1 << face, 0).unwrap();
                let base = -plant.offset();
                let visible = |d| plant.visible(&view, base - Vec3::Z * d, Vec3::ZERO);
                assert!(visible(RANGE).is_none());
                assert!(visible(-1.).is_none());
                let (model, origin, sample) = visible(RANGE - 0.0625).unwrap();
                assert_eq!(sample, cell + n);
                assert_eq!(origin, Vec3::NEG_Z * (RANGE - 0.0625));
                assert!(seen.insert(model));
                let vertices = &cache[model];
                assert_eq!(vertices.len() % 8, 0);
                assert!(vertices.len() >= 48);
                for v in vertices {
                    assert_eq!(v.material[2] / 4, MAPPING);
                    assert_eq!(v.material[3], texture::atlas_row(b));
                    assert_eq!(v.grain[1], n.dot(IVec3::new(1, 2, 3)) as i16);
                    // The frustum cube must include full scale and wind.
                    assert!(Vec3::from_array(v.position).length() * 1.1 + 0.08 < 0.5);
                }
                for leaf in vertices[8..].as_chunks::<8>().0 {
                    let [ridge, root, left, tip, _, _, right, _] =
                        leaf.map(|v| Vec3::from_array(v.position));
                    let normal = (left - root).cross(right - root).normalize();
                    assert!(normal.dot(ridge - root).abs() > 0.002);
                    assert!(tip.dot(n.as_vec3()) > root.dot(n.as_vec3()));
                }
            }
        }
        assert_eq!(seen.len(), COUNT);
    }

    #[test]
    fn anchors_stay_inside_rotated_slopes_and_inverted_crowns() {
        for shape in Shape::ALL {
            for pose in (0..16).step_by(2) {
                let Some(b) = Block::shaped(Block::RED.id(), 0, pose, shape) else {
                    continue;
                };
                for (face, normal) in NORMALS.into_iter().enumerate() {
                    for seed in [0, 0x2545a400, 0xfffffffc] {
                        let sprig = Plant::sprig(IVec3::ZERO, b, 1 << face, seed);
                        let Some(plant) = sprig else {
                            if normal.y != 0 {
                                let x = (4 + ((seed >> 8) % 9)) as f32 / 16.;
                                let z = (4 + ((seed >> 16) % 9)) as f32 / 16.;
                                assert!(b.thickness(x, z) <= 1. / 16.);
                            }
                            continue;
                        };
                        let p = plant.offset();
                        assert_eq!(p.floor(), Vec3::ZERO);
                        assert!(p.y > b.bottom_height(p.x, p.z));
                        assert!(p.y < b.surface_height(p.x, p.z));
                    }
                }
            }
        }
    }

    #[test]
    fn covering_an_edge_or_mining_the_owner_removes_the_sprig_across_chunks() {
        let p = (0..16)
            .map(|z| i64vec3(15, 5, z))
            .find(|&p| noise(p) & 3 == 0)
            .unwrap();
        let mut world = World::default();
        world.set(p, Block::LEAVES);
        for n in NORMALS {
            if n != IVec3::X {
                world.set(p + n.as_i64vec3(), Block::STONE);
            }
        }
        let lights = LightMap::uniform(Light::SKY);
        let sprigs = |w: &World| build_chunk(w, I64Vec3::ZERO, &lights).1;
        let old = sprigs(&world);
        assert_eq!(old.len(), 1);
        world.set_edit(p + I64Vec3::X, Block::STONE);
        assert!(sprigs(&world).is_empty());
        world.set_edit(p + I64Vec3::X, Block::AIR);
        assert_eq!(sprigs(&world)[0].offset(), old[0].offset());
        world.set_edit(p, Block::AIR);
        assert!(sprigs(&world).is_empty());
    }
}
