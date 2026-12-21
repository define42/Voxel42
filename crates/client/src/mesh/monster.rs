//! Articulated creature meshes. Model coordinates use sixteenths of a block,
//! with the feet at the origin and the face looking down the negative Z axis.
mod cinderhorn;
mod mireling;
mod riftwing;
use cinderhorn::cinderhorn;
use mireling::mireling;
use riftwing::riftwing;

use super::{CORNERS, NORMALS, Vertex};
use crate::texture::skins::*;
use glam::{IVec3, Quat, Vec3, vec3};
use voxel42_world::combat::Monster;

const INK: u32 = 0x211635;
// Hide and luminous markings. Zero retains the species' natural pigments.
const PALETTES: [(u32, u32); 8] = [
    (0, 0),
    (0x448cff, 0x8cffff),
    (0xff3022, 0xffe754),
    (0xffbb1d, 0x59eaff),
    (0x13e4ad, 0xff7048),
    (0xf63ab8, 0xb5ff62),
    (0xffefcd, 0xff1a35),
    (0x5548b5, 0xff9838),
];
// The low 24 bits multiply the map. The high byte holds the page index
// and a separate bit for untextured luminous pieces such as the irises.
const fn skin(page: u32, tint: u32) -> u32 {
    tint | page << 25
}

// Keep the glow separate from surface light, including in dark caves.
const fn glow(tint: u32) -> u32 {
    tint | 1 << 24
}

struct Model<'a> {
    vertices: &'a mut Vec<Vertex>,
    origin: Vec3,
    rotation: Quat,
    unit: f32,
    palette: (u32, u32),
    hurt: i16,
    wounds: u8,
    flinch: f32,
    fall: f32,
}

impl Model<'_> {
    // All parts attached to a joint inherit its pivot, including smaller
    // animated joints such as a wing's fingers or a charging beast's jaw.
    fn joint(&mut self, pivot: Vec3, rotation: Quat, draw: impl FnOnce(&mut Self)) {
        let saved = (self.origin, self.rotation);
        self.origin += self.rotation * (pivot - rotation * pivot);
        self.rotation *= rotation;
        draw(self);
        (self.origin, self.rotation) = saved;
    }

    fn face(&mut self, corners: [Vec3; 4], tint: u32, uv: [usize; 4]) {
        let page = tint >> 25;
        // Creature lighting comes from the instance. Use the spare night
        // channels for the coat, leaving blood, gums and bone alone.
        let coat = match page {
            MIRE | BASALT | OXIDE | CHITIN | WEB => self.palette.0,
            BILE => self.palette.1,
            _ => 0,
        };
        let [_, r, g, b] = coat.to_be_bytes();
        let luminous = tint & (1 << 24) != 0;
        let tint = if luminous && self.hurt < 0 {
            0x2e1421
        } else if luminous && self.palette.1 != 0 {
            self.palette.1
        } else {
            tint
        };
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize();
        let shade = 0.94 + 0.12 * normal.y - 0.075 * normal.x - 0.045 * normal.z;
        let rgb = vec3(
            (tint >> 16 & 255) as f32,
            (tint >> 8 & 255) as f32,
            (tint & 255) as f32,
        );
        for (i, p) in corners.into_iter().enumerate() {
            let (s, t) = CORNERS[uv[i]];
            let mut vertex = Vertex::new(
                p * self.unit,
                [(s > 0) as i8, (t < 0) as i8, page as i8, -5],
                rgb * (shade / 255.),
            );
            vertex.grain = [i16::from(luminous && self.hurt >= 0), self.hurt];
            vertex.night = [r, g, b, self.wounds];
            self.vertices.push(vertex);
        }
    }

    fn piece(&mut self, center: Vec3, size: Vec3, tint: u32) {
        self.prism(center, size, 1., tint);
    }

    // Square-section pieces and tapered horn tips share the same topology.
    fn prism(&mut self, center: Vec3, size: Vec3, tip: f32, tint: u32) {
        for face in NORMALS {
            let v = if face.y == 0 { IVec3::Y } else { IVec3::NEG_Z };
            let u = v.cross(face);
            // Blood belongs on the tip of a fang. Keep caps at their
            // respective ends of the texture, even when the jaw rotates.
            let uv = match tint >> 25 {
                HORN | FANG if face.y < 0 => [0, 1, 1, 0],
                HORN | FANG if face.y > 0 => [3, 2, 2, 3],
                MIRE | BASALT | OXIDE => {
                    // Stable variation between adjacent plates and scales.
                    let index = self.vertices.len() / 4;
                    [0, 1, 2, 3].map(|i| (i + index + index / 6) % 4)
                }
                _ => [0, 1, 2, 3],
            };
            self.face(
                CORNERS.map(|(i, j)| {
                    let mut d = (face + u * i + v * j).as_vec3();
                    if d.y > 0. {
                        d.x *= tip;
                        d.z *= tip;
                    }
                    self.origin + self.rotation * (center + d * size * 0.5)
                }),
                tint,
                uv,
            );
        }
    }

    fn limb(&mut self, a: Vec3, b: Vec3, base: f32, tip: f32, tint: u32) {
        let length = (b - a).length();
        let center = (a + b) * 0.5;
        let q = Quat::from_rotation_arc(Vec3::Y, (b - a) / length);
        self.joint(center, q, |m| {
            m.prism(center, vec3(base, length, base), tip / base, tint)
        });
    }

    // The thin web of a wing must cast shadows and show its underside.
    fn membrane(&mut self, a: Vec3, b: Vec3, c: Vec3, tint: u32) {
        let [a, b, c] = [a, b, c].map(|p| self.origin + self.rotation * p);
        self.face([a, b, c, a], tint, [0, 1, 2, 0]);
        self.face([b, a, c, b], tint, [1, 0, 2, 1]);
    }
}

// Flight is along local -Z. Trails rotate about that axis so the core
// stays centered on the damaging point even when firing straight down.
fn projectile(m: &mut Model<'_>, kind: u8, t: f32, accent: u32) {
    let (core, rim) = match kind {
        0 => (0xeaff9b, 0x80e817),
        1 => (0xffe186, 0xff4309),
        _ => (0x98faff, 0x985aff),
    };
    let trail = glow(if accent == 0 { rim } else { accent });
    m.rotation *= Quat::from_rotation_z(t * 7.);
    match kind {
        0 => {
            // A swollen glob with a bright center and separating droplets.
            m.prism(Vec3::ZERO, vec3(4.5, 4.5, 4.5), 0.87, glow(rim));
            m.piece(Vec3::NEG_Z * 1.9, vec3(2.6, 2.6, 1.25), glow(core));
            m.limb(Vec3::Z, Vec3::Z * 7., 3.4, 0.38, trail);
            for i in 0..3 {
                let f = (t * 2.8 + i as f32 / 3.).fract();
                let p = vec3((f * 8.).sin() * 1.6, (f * 6.).cos(), 3. + f * 9.);
                m.piece(p, Vec3::splat(1.7 - 1.4 * f), trail);
            }
        }
        1 => {
            // A hot coal wrapped in flickering ribbons of flame.
            m.piece(Vec3::ZERO, Vec3::splat(4.8), glow(core));
            m.limb(Vec3::Z, Vec3::Z * 13., 4.4, 0.15, glow(rim));
            for i in 0..4 {
                let side = Quat::from_rotation_z(i as f32 * std::f32::consts::FRAC_PI_2) * Vec3::X;
                let length = 8. + (t * 16. + i as f32 * 2.).sin() * 2.;
                m.limb(
                    side * 2.35 - Vec3::Z,
                    side * 0.9 + Vec3::Z * length,
                    1.9,
                    0.15,
                    trail,
                );
            }
        }
        _ => {
            // A split crystal, with a bright leading facet and swept fins.
            m.limb(Vec3::ZERO, Vec3::NEG_Z * 5., 3.9, 0.15, glow(core));
            m.limb(Vec3::ZERO, Vec3::Z * 14., 3.9, 0.12, glow(rim));
            for side in [-Vec3::X, Vec3::X] {
                m.limb(
                    side * 1.35 - Vec3::Z,
                    side * 3.3 + Vec3::Z * 8.,
                    1.85,
                    0.12,
                    trail,
                );
            }
        }
    }
}

pub fn build(vertices: &mut Vec<Vertex>, monster: Monster, time: f32, distance: f32, pace: f32) {
    vertices.clear();
    let hurt = monster.hurt.clamp(0., 1.);
    let palette = PALETTES[usize::from(monster.variant >> 2)];
    let mut m = Model {
        vertices,
        origin: Vec3::ZERO,
        rotation: Quat::from_rotation_y(-monster.yaw),
        unit: 1. / 16.,
        palette: (0, 0),
        hurt: 0,
        wounds: 0,
        flinch: 0.,
        fall: 0.,
    };
    let t = time + (monster.id % 127) as f32 * 0.73;
    if monster.projectile {
        m.rotation *= Quat::from_rotation_x((2. * hurt - 1.).asin());
        projectile(&mut m, monster.kind, t, palette.1);
        return;
    }
    m.unit *= monster.scale();
    m.palette = palette;
    let dead = monster.health == 0;
    // Pivot about the torso instead of swinging the whole body past the
    // kill position. Only the fall timer moves a dead creature.
    let (t, distance, pace, strike) = if dead {
        m.hurt = -1; // extinguish eyes, glands and emissive skin
        m.wounds = 255;
        m.fall = 1. - hurt * hurt * (3. - 2. * hurt);
        let (height, tilt) = match monster.kind {
            0 => (7., Quat::IDENTITY),
            1 => (12., Quat::from_rotation_z(-1.43 * m.fall)),
            _ => (8., Quat::from_rotation_x(1.47 * m.fall)),
        };
        let pivot = Vec3::Y * height;
        m.origin = m.rotation * (pivot - tilt * pivot);
        m.rotation *= tilt;
        (0., 0., 0., 0.)
    } else {
        let max = monster.max_health();
        m.wounds = (255 * u16::from(max.saturating_sub(monster.health)) / u16::from(max - 1)) as u8;
        m.hurt = (hurt.powi(2) * 470.) as i16;
        m.flinch = hurt * (hurt * 2.45).sin();
        (t, distance, pace, monster.attack.clamp(0., 1.))
    };
    match monster.kind {
        0 => mireling(&mut m, t, distance, pace, strike),
        1 => cinderhorn(&mut m, t, distance, pace, strike),
        2 => riftwing(&mut m, t, strike),
        _ => unreachable!("unknown creature"),
    }
    if dead {
        // Anchor the changing silhouette at ground level through the roll.
        let bottom = m
            .vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::INFINITY, f32::min);
        // Fold the lowest protruding spines and claws against the ground
        // so the torso does not balance on a single horn tip.
        let settle = m.fall * m.unit * [0.8, 4., 3.][monster.kind as usize];
        for v in m.vertices {
            let y = v.position[1] - bottom;
            v.position[1] = y - 0.8 * y.min(settle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::player::Position;

    fn creature(kind: u8) -> Monster {
        Monster {
            id: 1,
            kind,
            variant: 0,
            projectile: false,
            feet: Position::default(),
            yaw: 0.,
            health: 1,
            hurt: 0.,
            attack: 0.,
        }
    }

    #[test]
    fn variants_scale_every_joint_and_dye_only_the_hide_and_glow() {
        for kind in 0..=2 {
            let mut monster = creature(kind);
            let mut natural = Vec::new();
            build(&mut natural, monster, 0.6, 1.4, 0.8);
            let mut v = Vec::new();
            for variant in 0..32 {
                monster.variant = variant;
                monster.health = monster.max_health();
                build(&mut v, monster, 0.6, 1.4, 0.8);
                assert_eq!(v.len(), natural.len());
                let [_, r, g, b] = PALETTES[usize::from(variant >> 2)].0.to_be_bytes();
                assert!(v.iter().any(|p| p.night == [r, g, b, 0]));
                for (p, reference) in v.iter().zip(&natural) {
                    let scaled = Vec3::from_array(reference.position) * monster.scale();
                    assert!(scaled.abs_diff_eq(Vec3::from_array(p.position), 1e-5));
                    if p.material[2] == FANG as i8 {
                        assert_eq!(p.night, [0; 4]);
                        assert_eq!(p.light, reference.light);
                    }
                }
            }
        }
    }

    #[test]
    fn killing_blow_preserves_topology_and_leaves_grounded_motionless_bodies() {
        for kind in 0..=2 {
            let mut monster = creature(kind);
            monster.variant = 31;
            let mut v = Vec::new();
            build(&mut v, monster, 0., 0., 0.);
            let count = v.len();
            monster.health = 0;
            for step in (0..=10).rev() {
                monster.hurt = step as f32 * 0.1;
                build(&mut v, monster, 0., 0., 0.);
                assert_eq!(v.len(), count);
                assert!(v.iter().all(|p| p.grain == [0, -1] && p.night[3] == 255));
                assert!(v.iter().all(|p| p.position[1] >= 0.));
                assert!(v.iter().any(|p| p.position[1] == 0.));
                for face in v.as_chunks::<4>().0 {
                    let p = |i: usize| Vec3::from_array(face[i].position);
                    assert!((p(1) - p(0)).cross(p(2) - p(0)).length_squared() > 0.);
                }
            }
            let mut later = Vec::new();
            monster.attack = 1.;
            build(&mut later, monster, 93., 1., 1.);
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&v),
                bytemuck::cast_slice::<_, u8>(&later)
            );
        }
    }

    #[test]
    fn shots_are_luminous_and_the_trail_points_away_from_flight() {
        for kind in 0..=2 {
            let mut shot = creature(kind);
            shot.projectile = true;
            shot.variant = 13;
            let mut v = Vec::new();
            for (pitch, behind) in [(0., Vec3::Y), (0.5, Vec3::Z), (1., Vec3::NEG_Y)] {
                shot.hurt = pitch;
                build(&mut v, shot, 1.2, 0., 0.);
                assert!(v.len() <= 6 * 24);
                assert!(v.iter().all(|p| p.grain == [1, 0]));
                let along = |p: &Vertex| Vec3::from_array(p.position).dot(behind);
                assert!(v.iter().any(|p| along(p) > 0.4));
                assert!(v.iter().any(|p| along(p) < -0.1));
            }
        }
    }

    #[test]
    fn poses_reuse_the_same_vertex_buffer_and_carry_hit_effects() {
        for kind in 0..=2 {
            let mut monster = creature(kind);
            let mut v = Vec::new();
            build(&mut v, monster, 0., 0., 0.);
            let count = v.len();
            assert!(count > 0 && count % 4 == 0);
            assert!(v.iter().any(|p| p.grain[0] == 1));
            assert!(v.iter().all(|p| p.grain[1] == 0));
            for step in 0..12 {
                let t = step as f32 * 0.1;
                monster.hurt = 1.;
                monster.attack = (1. - t).max(0.);
                build(&mut v, monster, t, t, 1.);
                assert_eq!(v.len(), count);
                for face in v.as_chunks::<4>().0 {
                    let p = |i: usize| Vec3::from_array(face[i].position);
                    assert!((p(1) - p(0)).cross(p(2) - p(0)).length_squared() > 0.);
                    assert!(
                        face.iter()
                            .all(|v| v.material[3] == -5 && v.grain[1] == 470)
                    );
                }
            }
        }
    }

    #[test]
    fn skins_stay_on_their_joints_and_wounds_follow_health() {
        for (kind, page) in [MIRE, BASALT, WEB].into_iter().enumerate() {
            let mut monster = creature(kind as u8);
            monster.health = monster.max_health();
            let mut rest = Vec::new();
            build(&mut rest, monster, 0., 0., 0.);
            assert!(rest.iter().any(|v| v.material[2] == page as i8));
            assert!(rest.iter().any(|v| v.material[2] == FANG as i8));
            assert!(rest.iter().all(|v| v.night[3] == 0));
            let mut moving = Vec::new();
            monster.attack = 1.;
            monster.health = 1;
            build(&mut moving, monster, 3., 1., 1.);
            assert!(moving.iter().all(|v| v.night[3] == 255));
            assert!(
                rest.iter()
                    .map(|v| v.material)
                    .eq(moving.iter().map(|v| v.material))
            );
            assert!(
                rest.iter()
                    .zip(&moving)
                    .any(|(a, b)| a.position != b.position)
            );
        }
    }

    #[test]
    fn positive_yaw_turns_the_face_from_north_to_east_about_the_feet() {
        for kind in 0..=2 {
            let mut monster = creature(kind);
            let mut north = Vec::new();
            build(&mut north, monster, 0., 0., 0.);
            monster.yaw = std::f32::consts::FRAC_PI_2;
            let mut east = Vec::new();
            build(&mut east, monster, 0., 0., 0.);
            for (a, b) in north.iter().zip(&east) {
                let [x, y, z] = a.position;
                assert!(Vec3::from_array(b.position).abs_diff_eq(vec3(-z, y, x), 1e-5));
            }
        }
    }
}
