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
use voxel42_world::combat::{MAX_HEALTH, Monster};

const INK: u32 = 0x211635;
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
    hurt: i16,
    wounds: u8,
    flinch: f32,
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
                p / 16.,
                [(s > 0) as i8, (t < 0) as i8, page as i8, -5],
                rgb * (shade / 255.),
            );
            vertex.grain = [((tint >> 24) & 1) as i16, self.hurt];
            vertex.night[3] = self.wounds;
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

pub fn build(vertices: &mut Vec<Vertex>, monster: Monster, time: f32, distance: f32, pace: f32) {
    vertices.clear();
    let max = MAX_HEALTH[monster.kind as usize];
    let hurt = monster.hurt.clamp(0., 1.);
    let mut m = Model {
        vertices,
        origin: Vec3::ZERO,
        rotation: Quat::from_rotation_y(-monster.yaw),
        hurt: (hurt.powi(2) * 470.) as i16,
        wounds: (255 * u16::from(max.saturating_sub(monster.health)) / u16::from(max - 1)) as u8,
        flinch: hurt * (hurt * 2.45).sin(),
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
            monster.health = MAX_HEALTH[kind];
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
