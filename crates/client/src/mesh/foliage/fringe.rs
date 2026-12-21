//! Decorative geometry at exposed moss and cactus faces. The owner is the
//! only cell with collision, lighting, targeting or saved state.
use super::{GARDEN, NORMALS, Plant, Vertex, sprig, texture};
use glam::{IVec3, Vec3, vec3};
use std::f32::consts::TAU;
use voxel42_world::{Block, Shape};

const MAPPING: i8 = 30;
const SIDES: [usize; 4] = [0, 1, 4, 5];
const TOP: usize = 2;
const BOTTOM: usize = 3;
// Four cactus sides, the top flower, the hanging moss and four moss sides.
const FLOWER: usize = SIDES.len();
const MOSS: usize = FLOWER + 1;
pub(super) const COUNT: usize = MOSS + 1 + SIDES.len();

pub(super) fn normal(i: usize) -> IVec3 {
    NORMALS[match i {
        FLOWER => TOP,
        MOSS => BOTTOM,
        _ if i < FLOWER => SIDES[i],
        _ => SIDES[i - MOSS - 1],
    }]
}

pub(in crate::mesh) fn decorate(
    plants: &mut Vec<Plant>,
    local: IVec3,
    b: Block,
    air: u8,
    seed: u32,
    below: Block,
) {
    let open = |face: usize| air & (1 << face) != 0;
    let mut add = |i: usize, anchor: IVec3| {
        plants.push(Plant {
            local: (local * 16 + anchor).to_array().map(|n| n as u8),
            variant: (GARDEN + sprig::COUNT + i) as u8,
        });
    };
    if b.material() == Block::CACTUS {
        // Cacti grow as upright columns with arms. A horizontal arm has an
        // open top but only its upturned end has cactus directly below it.
        if b.shape() != Shape::Cube {
            return;
        }
        for (i, face) in SIDES.into_iter().enumerate() {
            if open(face) {
                add(i, IVec3::splat(8) + NORMALS[face] * 7);
            }
        }
        if open(TOP) && below.material() == Block::CACTUS && seed & 1 == 0 {
            add(FLOWER, IVec3::new(8, 15, 8));
        }
        return;
    }

    // One tassel beneath a hanging vine and a smaller fringe down its sides.
    // Inset the stem in the actual folded surface, including inverted corners.
    let a = 4 + ((seed >> 8) % 9) as i32;
    let c = 4 + ((seed >> 16) % 9) as i32;
    if open(BOTTOM) {
        let (u, v) = (a as f32 / 16., c as f32 / 16.);
        let y = (b.bottom_height(u, v) * 16.).floor() as i32 + 1;
        if (y as f32) < b.surface_height(u, v) * 16. {
            add(MOSS, IVec3::new(a, y, c));
        }
    }
    for (i, face) in SIDES.into_iter().enumerate() {
        if !open(face) || seed & (1 << i) == 0 {
            continue;
        }
        let n = NORMALS[face];
        let x = if n.x == 0 { a } else { 8 + n.x * 7 };
        let z = if n.z == 0 { c } else { 8 + n.z * 7 };
        let (u, v) = (x as f32 / 16., z as f32 / 16.);
        let y = (8 + ((seed >> (4 * i)) % 5) as i32)
            .min((b.surface_height(u, v) * 16.).ceil() as i32 - 1);
        if y >= 7 && (y as f32) > b.bottom_height(u, v) * 16. {
            add(MOSS + 1 + i, IVec3::new(x, y, z));
        }
    }
}

pub(super) fn models() -> impl Iterator<Item = Vec<Vertex>> {
    (0..COUNT).map(|i| {
        let n = normal(i).as_vec3();
        match i {
            FLOWER => blossom(),
            _ if i < FLOWER => spines(n),
            _ => tassel(n),
        }
    })
}

// A single four-byte instance covers all eight tufts of a face. Pack each
// tuft's root relative to that face in grain.y so it stays on its rib as
// the needles shrink in the distance. Coordinates run along positive X or Z.
fn spines(n: Vec3) -> Vec<Vertex> {
    let mut out = Vec::with_capacity(8 * 3 * 4);
    let tangent = if n.x == 0. { Vec3::X } else { Vec3::Z };
    let row = texture::atlas_row(Block::CACTUS);
    for rib in 0..4 {
        for tier in 0..2 {
            let u = 2 + 4 * rib;
            let y = 2 + 4 * (rib % 2) + 8 * tier;
            let packed = if n.x == 0. {
                u | y << 4 | 8 << 8
            } else {
                8 | y << 4 | u << 8
            };
            for i in 0..3 {
                let (s, c) = (TAU * (i as f32 / 3. + rib as f32 * 0.18)).sin_cos();
                let across = tangent * c + Vec3::Y * s;
                let tip = n * (0.157 + 0.017 * c) + (Vec3::Y * c - tangent * s) * 0.077;
                let base = n * 0.052;
                for (p, t) in [
                    (base - across * 0.015, 0.),
                    (base + across * 0.015, 0.),
                    (tip + across * 0.001, 1.),
                    (tip - across * 0.001, 1.),
                ] {
                    let color = vec3(0.75, 0.47, 0.17).lerp(vec3(1., 0.97, 0.72), t);
                    let mut v = Vertex::new(p, [0, 0, MAPPING * 4 + 1, row], color);
                    v.grain[1] = packed;
                    out.push(v);
                }
            }
        }
    }
    out
}

fn tassel(n: Vec3) -> Vec<Vertex> {
    let mut out = Vec::new();
    let row = texture::atlas_row(Block::MOSS);
    let underside = n.y < 0.;
    let axis = if underside { Vec3::X } else { Vec3::Y.cross(n) };
    for (index, length) in [0.26, 0.40, 0.32].into_iter().enumerate() {
        let branch = index as f32 - 1.;
        let spread = axis * (0.08 * branch);
        let side = if underside { Vec3::Z * branch } else { n };
        let knee = spread + n * 0.099 + side * 0.035 - Vec3::Y * 0.025;
        let end = spread * 1.4 + side * 0.111 - Vec3::Y * length;
        // Start together inside the attachment, even on a sloping underside.
        let mut a = Vec3::ZERO;
        let mut width = axis * 0.012;
        let mut bend = 0;
        // Taper and twist the ribbon as it leaves the face. The shared
        // endpoints have equal bend weights so wind cannot separate them.
        for (b, next, motion) in [
            (knee, axis * 0.032, 130),
            (
                knee.lerp(end, 0.48) + axis * 0.031,
                (axis + side) * 0.021,
                490,
            ),
            (end, axis * 0.003, 1000),
        ] {
            for (p, t) in [
                (a - width, bend),
                (a + width, bend),
                (b + next, motion),
                (b - next, motion),
            ] {
                let color = vec3(0.055, 0.29, 0.21).lerp(vec3(0.57, 0.87, 0.31), t as f32 / 1000.)
                    * (0.95 + 0.13 * branch);
                let mut v = Vertex::new(p, [0, 0, MAPPING * 4, row], color);
                v.grain[0] = t;
                out.push(v);
            }
            (a, width, bend) = (b, next, motion);
        }
    }
    out
}

fn blossom() -> Vec<Vertex> {
    let mut out = Vec::new();
    let row = texture::atlas_row(Block::CACTUS);
    let mut quad = |points: [Vec3; 4], color| {
        out.extend(points.map(|p| Vertex::new(p, [0, 0, MAPPING * 4 + 2, row], color)));
    };
    for i in 0..8 {
        let (s, c) = (TAU * i as f32 / 8.).sin_cos();
        let radial = vec3(c, 0., s);
        let side = vec3(-s, 0., c);
        let y = Vec3::Y;
        let mid = radial * 0.12 + y * 0.15;
        let tip = radial * 0.194 + y * (0.19 + c * 0.03);
        let ridge = mid + y * 0.027;
        for sign in [-1., 1.] {
            quad(
                [y * 0.043, mid + side * (0.064 * sign), tip, ridge],
                vec3(1., 0.24 + 0.11 * sign, 0.38 + 0.12 * c),
            );
        }
        quad(
            [
                y * 0.07,
                y * 0.15 + radial * 0.065 - side * 0.036,
                y * 0.22,
                y * 0.15 + radial * 0.065 + side * 0.036,
            ],
            vec3(1., 0.82 + c * 0.12, 0.13),
        );
    }
    out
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
    fn cactus_tuft_offsets_follow_the_four_ribs_in_both_directions() {
        for (i, face) in SIDES.into_iter().enumerate() {
            let n = NORMALS[face].as_vec3();
            let vertices = spines(n);
            let mut seen = std::collections::HashSet::new();
            for tuft in vertices.as_chunks::<12>().0 {
                let code = tuft[0].grain[1];
                let [x, y, z] = [code & 15, (code >> 4) & 15, (code >> 8) & 15];
                let (u, depth) = if n.x == 0. { (x, z) } else { (z, x) };
                assert_eq!(depth, 8);
                assert_eq!(u % 4, 2);
                assert_eq!(y % 8, 2 + 4 * (u / 4 % 2));
                assert!(seen.insert((u, y)));
                for v in tuft {
                    assert_eq!(v.grain, [0, code]);
                    assert_eq!(v.material[2], MAPPING * 4 + 1);
                    let offset = vec3(x as f32, y as f32, z as f32) / 16. - 0.5;
                    assert!((Vec3::from_array(v.position) + offset).abs().max_element() < 0.5);
                }
            }
            assert_eq!(seen.len(), 8);
            assert_eq!(normal(i), NORMALS[face]);
        }
    }

    #[test]
    fn exposed_fringe_samples_the_correct_neighbor_and_culls_at_range() {
        let eye = Position::new(I64Vec3::ZERO, Vec3::ZERO);
        let view = View::new(eye, Mat4::perspective_rh(1.2, 1.5, 0.04, 100.), 32.);
        let models = foliage::models().collect::<Vec<_>>();
        let mut plants = Vec::new();
        let loc = IVec3::splat(15);
        decorate(&mut plants, loc, Block::CACTUS, 63, 0, Block::CACTUS);
        decorate(&mut plants, loc, Block::MOSS, 63, u32::MAX, Block::MOSS);
        assert_eq!(plants.len(), COUNT);
        for (i, plant) in plants.into_iter().enumerate() {
            let near = -plant.offset() - Vec3::Z * (sprig::RANGE - 0.125);
            let (index, _, light) = plant.visible(&view, near, Vec3::ZERO).unwrap();
            assert_eq!(light, loc + normal(i));
            assert!(plant.visible(&view, near - Vec3::Z, Vec3::ZERO).is_none());
            assert!(
                plant
                    .visible(&view, -plant.offset() + Vec3::Z, Vec3::ZERO)
                    .is_none()
            );
            let species = if i < MOSS { Block::CACTUS } else { Block::MOSS };
            let model = &models[index];
            assert_eq!(model.len() % 4, 0);
            for v in model {
                assert_eq!(v.material[3], texture::atlas_row(species));
                assert_eq!(v.material[2] / 4, MAPPING);
                assert!(Vec3::from_array(v.position).length() + 0.08 < 0.5);
            }
            if species == Block::MOSS {
                assert_eq!(model[0].grain[0], 0);
                assert!(model.iter().any(|v| v.grain[0] == 1000));
            }
        }
    }

    #[test]
    fn edits_at_chunk_edges_hide_and_restore_only_exposed_details() {
        let mut world = World::default();
        let lights = LightMap::uniform(Light::SKY);
        let count = |w: &World| build_chunk(w, I64Vec3::ZERO, &lights).1.len();
        let p = (0..16)
            .map(|z| i64vec3(15, 15, z))
            .find(|&p| noise(p) & 1 == 0)
            .unwrap();
        world.set(p, Block::CACTUS);
        assert_eq!(count(&world), 4);
        world.set(p - I64Vec3::Y, Block::CACTUS);
        assert_eq!(count(&world), 9);
        world.set_edit(p + I64Vec3::Y, Block::STONE);
        assert_eq!(count(&world), 8);
        world.set_edit(p + I64Vec3::X, Block::STONE);
        assert_eq!(count(&world), 7);
        world.set_edit(p + I64Vec3::Y, Block::AIR);
        assert_eq!(count(&world), 8);
        world.set_edit(p, Block::AIR);
        world.set_edit(p - I64Vec3::Y, Block::AIR);
        assert_eq!(count(&world), 0);
        let vine = i64vec3(1, 0, 1);
        world.set(vine, Block::MOSS);
        let hanging = count(&world);
        world.set_edit(vine - I64Vec3::Y, Block::STONE);
        assert_eq!(count(&world) + 1, hanging);
        world.set_edit(vine, Block::AIR);
        assert_eq!(count(&world), 0);
    }
}
