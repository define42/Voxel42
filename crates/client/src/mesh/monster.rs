//! Articulated creature meshes. Model coordinates use sixteenths of a block,
//! with the feet at the origin and the face looking down the negative Z axis.
use super::{CORNERS, NORMALS, Vertex};
use glam::{IVec3, Quat, Vec3, vec3};
use voxel42_world::combat::Monster;

const INK: u32 = 0x211635;
const BONE: u32 = 0xffecb2;
const SHINE: u32 = glow(0xffffff);

// Keep the glow separate from surface light, including in dark caves.
const fn glow(tint: u32) -> u32 {
    tint | 1 << 24
}

struct Model<'a> {
    vertices: &'a mut Vec<Vertex>,
    origin: Vec3,
    rotation: Quat,
    hurt: i16,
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

    fn face(&mut self, corners: [Vec3; 4], tint: u32) {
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
            let (s, t) = CORNERS[i];
            let mut vertex = Vertex::new(
                p / 16.,
                [(s > 0) as i8, (t < 0) as i8, 0, -5],
                rgb * (shade / 255.),
            );
            vertex.grain = [(tint >> 24) as i16, self.hurt];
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
        self.face([a, b, c, a], tint);
        self.face([c, b, a, c], tint);
    }
}

pub fn build(vertices: &mut Vec<Vertex>, monster: Monster, time: f32, distance: f32, pace: f32) {
    vertices.clear();
    let mut m = Model {
        vertices,
        origin: Vec3::ZERO,
        rotation: Quat::from_rotation_y(-monster.yaw),
        hurt: (monster.hurt.clamp(0., 1.).powi(2) * 650.) as i16,
    };
    let t = time + (monster.id % 127) as f32 * 0.73;
    let strike = monster.attack.clamp(0., 1.);
    match monster.kind {
        0 => mireling(&mut m, t, distance, pace, strike),
        1 => cinderhorn(&mut m, t, distance, pace, strike),
        2 => riftwing(&mut m, t, strike),
        _ => unreachable!("unknown creature"),
    }
}

// A squat marsh ambusher. The eyes and flower ride the head, while the
// rear haunches unfold to push the whole body clear of the ground.
fn mireling(m: &mut Model<'_>, t: f32, distance: f32, pace: f32, strike: f32) {
    const JADE: u32 = 0x17a58a;
    const MOSS: u32 = 0x76ce52;
    const LEAF: u32 = 0x388849;
    const DEEP: u32 = 0x105462;
    const GOLD: u32 = 0xffb837;
    let hop = (distance * 4.8).sin().max(0.) * pace;
    let breathe = (t * 3.).sin();
    let lift = hop * 2.8;
    let y = lift + breathe * 0.32;
    let z = -strike * 1.6;
    m.piece(vec3(0., 6. + y, 1.8), vec3(12., 7., 10.), JADE);
    m.prism(vec3(0., 9. + y, 2.4), vec3(12.5, 4., 9.), 0.72, LEAF);
    m.piece(vec3(0., 4.5 + y, -1.7), vec3(10., 4.5, 6.), GOLD);
    for s in [-1., 1.] {
        let knee = vec3(s * 7., 4.8 + y, 3.8);
        let ankle = vec3(s * 8., 1.3 + lift, 5. + hop * 2.);
        m.limb(knee, ankle, 4.7, 2.7, DEEP);
        m.piece(knee, vec3(4., 4.6, 6.), LEAF);
        m.piece(knee + vec3(0., 2.3, 1.), vec3(2., 0.6, 3.), MOSS);
        m.piece(ankle - Vec3::Y * 0.55, vec3(4., 1.5, 5.), JADE);
        let hand = vec3(s * 6., 1. + lift, -5. + z);
        m.limb(vec3(s * 5., 6. + y, -1.), hand, 2.8, 1.8, JADE);
        m.piece(hand, vec3(3.6, 1.5, 2.8), DEEP);
        for toe in [-1., 1.] {
            m.piece(hand + vec3(toe, -0.4, -1.6), vec3(1.3, 1.2, 2.), GOLD);
        }
    }
    let head = vec3(0., 9. + y, -2.8 + z);
    m.origin += m.rotation * head;
    m.joint(
        Vec3::ZERO,
        Quat::from_rotation_x(0.06 * breathe - strike * 0.26),
        |m| {
            m.piece(Vec3::ZERO, vec3(14., 5.8, 9.), JADE);
            m.prism(vec3(0., 2.8, 0.), vec3(14.5, 1.7, 9.3), 0.87, MOSS);
            m.piece(vec3(0., -0.8, -4.55), vec3(11., 1.5, 0.65), INK);
            m.piece(vec3(0., -2.45 - strike, -2.1), vec3(12., 2.3, 5.5), GOLD);
            m.piece(
                vec3(0., -1. - strike, -4.7 - strike * 4.),
                vec3(3.2, 0.88, 0.8 + strike * 8.),
                0xff587c,
            );
            for s in [-1., 1.] {
                m.piece(vec3(s * 1.5, 1.2, -4.57), vec3(0.8, 0.7, 0.4), DEEP);
                m.piece(vec3(s * 4., -0.7, -5.), vec3(1., 1.35, 0.6), BONE);
                m.piece(vec3(s * 4.8, 3.7, -1.8), vec3(5., 5., 5.8), LEAF);
                m.piece(vec3(s * 4.8, 3.75, -4.7), vec3(4.5, 4., 0.95), DEEP);
                m.piece(
                    vec3(s * 4.8, 3.8, -5.2),
                    vec3(3.8, 3.25, 0.59),
                    glow(0xffcd38),
                );
                m.piece(vec3(s * 4.5, 3.82, -5.55), vec3(1.75, 2.7, 0.36), INK);
                m.piece(vec3(s * 4.12, 4.6, -5.75), vec3(0.88, 0.9, 0.28), SHINE);
                m.limb(
                    vec3(s * 2.35, 4.9, -4.9),
                    vec3(s * 7.4, 6.6, -4.9),
                    1.2,
                    1.5,
                    MOSS,
                );
                m.piece(vec3(s * 6.92, 0.3, -1.9), vec3(0.65, 1.7, 1.7), MOSS);
            }
            // A little water lily nestled between the brows.
            for s in [-1., 1.] {
                m.limb(
                    vec3(0., 3.7, 1.4),
                    vec3(s * 2.8, 5.7, 1.8),
                    1.9,
                    0.45,
                    0xff687b,
                );
                m.limb(
                    vec3(0., 3.7, 1.4),
                    vec3(0., 5.3, 1.4 + s * 2.3),
                    1.9,
                    0.45,
                    0xff92ae,
                );
            }
            m.piece(vec3(0., 5.1, 1.4), vec3(1.7, 1.9, 1.7), glow(GOLD));
        },
    );
}

// A stocky furnace beast. The two diagonal pairs of hooves alternate.
// As the head drops into a charge, the shield, tusks and jaw move with it.
fn cinderhorn(m: &mut Model<'_>, t: f32, distance: f32, pace: f32, strike: f32) {
    const COAL: u32 = 0x332640;
    const BASALT: u32 = 0x564660;
    const OXIDE: u32 = 0xb13934;
    const SCARLET: u32 = 0xf35127;
    const EMBER: u32 = glow(0xff8418);
    let gait = distance * 3.4;
    let heave = (gait * 2.).cos() * pace * 0.52 + (t * 2.7).sin() * 0.22;
    let neck = vec3(0., 14. + heave, -5.);
    for s in [-1., 1.] {
        for end in [-1., 1.] {
            let swing = s * end * pace;
            let paw = vec3(
                s * 5.7,
                1.5 + (swing * gait.cos()).max(0.) * 2.,
                1.5 + end * 5.9 + swing * gait.sin() * 3.,
            );
            let hip = vec3(s * 5.4, 11. + heave, 1.5 + end * 5.1);
            let knee = hip.lerp(paw, 0.54) + Vec3::Z * end;
            m.limb(hip, knee, 5.6, 4.6, OXIDE);
            m.limb(knee + Vec3::Y * 0.8, paw, 4.4, 3.8, COAL);
            m.piece(paw + Vec3::Y * 1.38, vec3(4.4, 1.3, 4.6), SCARLET);
            m.piece(paw - Vec3::Z * 0.48, vec3(4.8, 3., 5.6), INK);
        }
    }
    m.piece(vec3(0., 12. + heave, 1.6), vec3(13.6, 10., 17.), OXIDE);
    m.piece(vec3(0., 16.8 + heave, 1.), vec3(15., 5., 15.), EMBER);
    for i in 0..3 {
        let y = 16.8 + heave - i as f32 * 0.63;
        let z = -3.8 + i as f32 * 5.6;
        let w = 18. - i as f32 * 0.8;
        m.prism(vec3(0., y, z), vec3(w, 8.5, 5.2), 0.78, COAL);
        m.prism(vec3(0., y + 4., z), vec3(w * 0.73, 1.5, 4.25), 0.93, BASALT);
        m.limb(
            vec3(0., y + 4., z),
            vec3(0., y + 8., z + 2.),
            3.8,
            0.5,
            SCARLET,
        );
        for s in [-1., 1.] {
            m.limb(
                vec3(s * (w * 0.5 - 0.8), y - 2., z - 0.45),
                vec3(s * (w * 0.5 - 2.), y + 2.7, z + 1.3),
                1.2,
                0.5,
                EMBER,
            );
        }
    }
    let tail = vec3((t * 3.9).sin() * 3., 14. + heave, 14.);
    m.limb(vec3(0., 12., 9.), tail, 2., 1.5, COAL);
    m.limb(tail - Vec3::Y, tail + vec3(0., 4., 1.), 3., 0.4, EMBER);

    m.origin += m.rotation * (neck - vec3(0., strike * 2., strike * 2.3));
    m.joint(
        Vec3::ZERO,
        Quat::from_rotation_x(-0.09 - 0.31 * strike),
        |m| {
            m.piece(Vec3::ZERO, vec3(14., 11., 10.), SCARLET);
            m.piece(vec3(0., -2.95, -3.6), vec3(12.5, 5.1, 8.), OXIDE);
            m.prism(vec3(0., -3., -7.), vec3(11., 5., 4.5), 0.90, COAL);
            m.piece(vec3(0., -5.3, -7.2), vec3(8.9, 1.3, 3.7), BASALT);
            m.prism(vec3(0., 5., -1.), vec3(12., 4., 9.2), 0.66, COAL);
            m.piece(vec3(0., 2.2, -5.4), vec3(4., 7.2, 3.2), BASALT);
            m.prism(vec3(0., 3.1, -7.), vec3(0.6, 4., 0.5), 3.2, EMBER);
            for s in [-1., 1.] {
                m.piece(vec3(s * 2.5, -2.8, -9.15), vec3(2.2, 1.9, 0.54), INK);
                m.piece(vec3(s * 2.5, -3.1, -9.47), vec3(1.3, 0.7, 0.32), EMBER);
                m.limb(
                    vec3(s * 4.15, -5., -8.3),
                    vec3(s * 4.95, -1.7, -10.),
                    1.8,
                    0.39,
                    BONE,
                );
                m.piece(vec3(s * 4.5, 1.15, -5.05), vec3(5., 4., 1.4), COAL);
                m.piece(
                    vec3(s * 4.4, 0.94, -5.8),
                    vec3(3.55, 2.22, 0.5),
                    glow(0xffad27),
                );
                m.piece(vec3(s * 4., 0.95, -6.1), vec3(1., 1.85, 0.28), INK);
                m.limb(
                    vec3(s * 1.7, 2.24, -5.7),
                    vec3(s * 7., 4.4, -5.4),
                    2.1,
                    2.4,
                    COAL,
                );
                let root = vec3(s * 5.5, 3.7, -1.);
                let elbow = vec3(s * 10.6, 5.4, -3.7);
                let point = vec3(s * 11.4, 8.4, -5.6);
                m.limb(root, elbow, 4.7, 3.8, 0xdc8844);
                m.limb(elbow - Vec3::Y * 0.6, point, 4., 3., 0xffc96e);
                m.limb(
                    point - Vec3::Y * 0.75,
                    vec3(s * 9.15, 12., -7.),
                    3.1,
                    0.35,
                    BONE,
                );
                m.limb(
                    vec3(s * 5., 0., 1.7),
                    vec3(s * 10., 1.8, 4.2),
                    3.,
                    1.,
                    OXIDE,
                );
            }
        },
    );
}

// A bat with split, luminous flight membranes. The distal wing flexes
// behind the elbow so the tips trail on each beat. Each rib is a solid.
fn riftwing(m: &mut Model<'_>, t: f32, strike: f32) {
    const PLUM: u32 = 0x522482;
    const IRIS: u32 = 0x8752e7;
    const ORCHID: u32 = 0xec6ee5;
    const ICE: u32 = glow(0x47f8ff);
    let beat = t * 12.;
    let lift = 0.7 + beat.cos() * 0.64;
    m.origin.y += lift;
    m.piece(vec3(0., 7.4, 1.), vec3(7.7, 7.2, 9.), PLUM);
    m.prism(vec3(0., 6., -1.), vec3(4., 4., 6.), 1.4, IRIS);
    m.prism(vec3(0., 5.4, -4.05), vec3(0.65, 3., 0.4), 4., ICE);
    let tail = vec3((t * 4.).sin() * 2.2, 5. + beat.sin(), 10.2);
    m.limb(vec3(0., 7., 3.), tail, 2.7, 0.8, PLUM);
    m.limb(tail, tail + vec3(0., 1.2, 2.7), 2., 0.5, ICE);
    for s in [-1., 1.] {
        m.limb(
            vec3(s * 2.1, 5., 1.),
            vec3(s * 2.7, 1.4, -0.6),
            2.4,
            1.6,
            INK,
        );
        m.limb(
            vec3(s * 2.7, 1.4, -0.6),
            vec3(s * 2.7, 0., -2. - strike * 2.),
            1.65,
            0.42,
            BONE,
        );

        let shoulder = vec3(s * 3., 9., 1.7);
        let wrist = vec3(s * 11., 14., 1.6);
        let wing = Quat::from_rotation_z(s * (beat.sin() * 0.42 - strike * 0.2));
        m.joint(shoulder, wing, |m| {
            let root = vec3(s * 3., 6., 3.8);
            let tip = vec3(s * 22., 9., 3.);
            let a = vec3(s * 8., 4.5, 5.8);
            m.membrane(shoulder, root, wrist, 0x793bbf);
            m.membrane(root, a, wrist, 0x9b59dd);
            m.limb(shoulder, wrist, 2.6, 1.7, PLUM);
            m.limb(wrist, wrist + vec3(s, 2.8, 0.), 1.8, 0.34, ICE);
            m.joint(
                wrist,
                Quat::from_axis_angle((a - wrist).normalize(), s * (beat - 1.1).sin() * 0.35),
                |m| {
                    let b = vec3(s * 12., 7., 5.4);
                    let c = vec3(s * 15., 4., 6.);
                    let d = vec3(s * 18., 8., 4.6);
                    m.membrane(wrist, a, b, IRIS);
                    m.membrane(wrist, b, c, ORCHID);
                    m.membrane(wrist, c, d, 0xb268f3);
                    m.membrane(wrist, d, tip, IRIS);
                    m.limb(wrist, tip, 1.9, 0.45, PLUM);
                    for finger in [a, c] {
                        m.limb(wrist, finger, 1.5, 0.45, PLUM);
                    }
                    m.limb(
                        wrist + vec3(s * 0.7, 0.1, -0.75),
                        tip - Vec3::Z * 0.3,
                        0.74,
                        0.15,
                        ICE,
                    );
                },
            );
        });
    }

    m.origin += m.rotation * vec3(0., 10.4, -2.3 - strike * 1.7);
    m.joint(Vec3::ZERO, Quat::from_rotation_x(-0.3 * strike), |m| {
        m.piece(Vec3::ZERO, vec3(10., 7.1, 7.3), IRIS);
        m.piece(vec3(0., -0.35, -3.45), vec3(9.3, 5., 1.5), INK);
        m.piece(vec3(0., -1.15, -4.42), vec3(1.85, 1.18, 0.75), ORCHID);
        for s in [-1., 1.] {
            let ear = vec3(s * 3.5, 2., 0.);
            let end = vec3(s * 6.6, 8., 0.8);
            m.limb(ear, end, 4., 0.58, PLUM);
            m.limb(
                ear - Vec3::Z * 1.6,
                end - vec3(s * 0.3, 1., 1.),
                2.,
                0.2,
                ORCHID,
            );
            m.limb(
                vec3(s * 1.1, -0.15, -4.35),
                vec3(s * 3.8, 0.8, -4.35),
                1.35,
                1.85,
                ICE,
            );
            m.limb(
                vec3(s * 2.25, -2., -4.),
                vec3(s * 2.1, -4. - strike, -4.45),
                1.05,
                0.25,
                BONE,
            );
            m.limb(
                vec3(s * 4.2, -1., -2.),
                vec3(s * 6., -3.3, -1.8),
                2.4,
                0.25,
                ORCHID,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::player::Position;

    fn creature(kind: u8) -> Monster {
        Monster {
            id: 1,
            kind,
            feet: Position::default(),
            yaw: 0.,
            health: 1,
            hurt: 0.,
            attack: 0.,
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
                            .all(|v| v.material[3] == -5 && v.grain[1] == 650)
                    );
                }
            }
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
