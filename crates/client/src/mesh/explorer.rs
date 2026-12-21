//! Remote explorers. The local model looks along -Z. Coordinates are in
//! sixteenths of a block so boots rest at y = 0 and eyes match the camera.
use super::{CORNERS, NORMALS, Vertex};
use glam::{IVec3, Quat, Vec3, vec3};

const COATS: [Vec3; 4] = [
    vec3(0.06, 0.84, 0.74),
    vec3(1., 0.33, 0.22),
    vec3(0.60, 0.43, 1.),
    vec3(1., 0.65, 0.09),
];
const BOOT: Vec3 = vec3(0.18, 0.13, 0.21);
const LINING: Vec3 = vec3(1., 0.85, 0.59);
const LEATHER: Vec3 = vec3(0.54, 0.25, 0.17);
const GLASS: Vec3 = vec3(0.055, 0.11, 0.20);
const GLOW: Vec3 = vec3(0.55, 1.21, 1.18);

pub fn build(id: u32, feet: Vec3, yaw: f32, stride: f32) -> Vec<Vertex> {
    let coat = COATS[id as usize % COATS.len()];
    let rotation = Quat::from_rotation_y(-yaw);
    let mut vertices = Vec::new();
    let mut piece = |center: Vec3, size: Vec3, tint: Vec3| {
        for face in NORMALS {
            let v = if face.y == 0 { IVec3::Y } else { IVec3::NEG_Z };
            let u = v.cross(face);
            let normal = rotation * face.as_vec3();
            let shade = 0.86 + 0.20 * normal.y - 0.085 * normal.x - 0.10 * normal.z;
            vertices.extend(CORNERS.map(|(i, j)| {
                let corner = (face + u * i + v * j).as_vec3();
                let p = center + size * corner * 0.5;
                Vertex::new(
                    feet + rotation * (p / 16.),
                    [(i > 0) as i8, (j < 0) as i8, 0, -3],
                    tint * shade,
                )
            }));
        }
    };
    // Quilted coat, utility belt and a leather pack with a rolled blanket.
    piece(vec3(0., 13., 0.), vec3(8., 10., 5.), coat);
    piece(vec3(0., 10., 0.), vec3(8.25, 1.5, 5.25), BOOT);
    piece(vec3(0., 10., -2.7), vec3(2., 1.5, 0.5), LINING);
    piece(vec3(0., 13., 4.), vec3(7., 8., 3.5), LEATHER);
    piece(vec3(0., 17., 4.), vec3(9., 2., 3.), LINING);
    piece(vec3(0., 14., 5.75), vec3(6., 1., 0.5), BOOT);
    piece(vec3(0., 14., 6.), vec3(1., 1.5, 0.5), LINING);
    // Hood with a deep inset visor and miner's headlamp.
    piece(vec3(0., 18., 0.), vec3(9., 2., 7.), LINING);
    piece(vec3(0., 23., 0.), vec3(10., 9., 8.), coat);
    piece(vec3(0., 23., -4.), vec3(8.5, 5.5, 1.5), GLASS);
    piece(vec3(0., 26., -3.), vec3(11., 1., 4.5), coat);
    piece(vec3(0., 27., -3.75), vec3(3.5, 3., 2.), BOOT);
    piece(vec3(0., 27., -5.), vec3(2., 2., 0.75), GLOW);
    for side in [-1., 1.] {
        let swing = side * stride;
        let lift = swing.max(0.);
        piece(vec3(side * 2., 23., -5.), vec3(1.25, 2.5, 0.75), GLOW);
        piece(vec3(side * 2.75, 14., -2.5), vec3(1., 6.5, 0.5), LEATHER);
        piece(vec3(side * 2.75, 13., -2.75), vec3(1.25, 0.75, 0.5), LINING);
        piece(vec3(side * 2., 5., swing), vec3(3.5, 7., 4.), coat * 0.68);
        piece(
            vec3(side * 2., 1.5 + lift, 2. * swing - 0.5),
            vec3(3.75, 3., 5.),
            BOOT,
        );
        piece(vec3(side * 5.5, 14., -swing), vec3(3., 7., 4.), coat);
        piece(
            vec3(side * 5.5, 10., -2. * swing),
            vec3(3.125, 3., 4.25),
            LEATHER,
        );
    }
    vertices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_yaw_direction_and_keeps_boots_on_ground() {
        let feet = vec3(10., -15., -65.);
        let first = build(1, feet, 0., 0.);
        let turned = build(2, feet, std::f32::consts::FRAC_PI_2, 0.);
        assert_ne!(first[0].light, turned[0].light);
        assert!(first.len().is_multiple_of(4));
        let mut bottom = f32::MAX;
        for (f, t) in first.iter().zip(&turned) {
            let a = Vec3::from_array(f.position) - feet;
            let b = Vec3::from_array(t.position) - feet;
            assert!(b.abs_diff_eq(vec3(-a.z, a.y, a.x), 0.00001));
            bottom = bottom.min(b.y);
        }
        assert_eq!(bottom, 0.);
    }
}
