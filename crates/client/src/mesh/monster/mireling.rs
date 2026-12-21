//! A low, broad amphibian. The hind legs drive the leap while the throat
//! swells independently and the forked tongue uncoils between the teeth.
use super::*;

const HIDE: u32 = skin(MIRE, 0xffffff);
const DARK: u32 = skin(MIRE, 0x7cb1b2);
const BELLY: u32 = skin(BILE, 0xefffcd);
const CLAW: u32 = skin(HORN, 0xe7ef9d);
const TEETH: u32 = skin(FANG, 0xffffff);
const GUM: u32 = skin(FLESH, 0xffffff);
const VENOM: u32 = glow(0xbafb24);

pub(super) fn mireling(m: &mut Model<'_>, t: f32, distance: f32, pace: f32, strike: f32) {
    let hop = (distance * 4.8).sin().max(0.) * pace;
    let breath = (t * 3.).sin();
    let lift = hop * 2.45;
    let y = lift + breath * 0.26 - m.fall * 2.;
    let z = -strike * 1.65 + m.flinch * 1.36;
    m.piece(vec3(0., 6.1 + y, 2.), vec3(12., 7., 10.), DARK);
    m.prism(vec3(0., 9. + y, 2.1), vec3(12.5, 5., 9.2), 0.63, HIDE);
    m.prism(
        vec3(0., 4.7 + y, -1.7),
        vec3(9.8 + breath * 0.49, 4.7, 5.8),
        1.07,
        BELLY,
    );
    for s in [-1., 1.] {
        // The hind legs uncoil and the front toes spread as the belly drops.
        let knee = vec3(s * (7. + m.fall), 4.7 + y, 3.8 + m.fall * 1.5);
        let ankle = vec3(
            s * (7.9 + 2. * m.fall),
            1.3 + lift,
            5. + hop * 2. + m.fall * (5. + s),
        );
        m.limb(knee, ankle, 4.5, 2.7, DARK);
        m.piece(knee, vec3(4.4, 5.5, 6.), HIDE);
        m.prism(ankle - Vec3::Y * 0.55, vec3(4., 1.5, 5.6), 0.8, DARK);
        let elbow = vec3(s * (7.8 + 1.2 * m.fall), 5.2 + y, -1.6);
        let hand = vec3(
            s * (7.3 + 4.4 * m.fall),
            1.1 + lift,
            -5.7 + z + m.fall * (1. + s),
        );
        m.limb(vec3(s * 4.8, 7.6 + y, 0.), elbow, 4.2, 2.9, HIDE);
        m.limb(elbow, hand, 3.3, 1.9, DARK);
        m.piece(hand, vec3(3.4, 1.52, 2.4), HIDE);
        for toe in [-1., 0., 1.] {
            m.limb(
                hand + vec3(toe, 0., -0.8),
                hand + vec3(toe * 1.65, -0.99, -3.35 + toe * toe * 0.65),
                1.22,
                0.12,
                CLAW,
            );
        }
        // Broken spines and luminous glands follow the back, not the head.
        for i in 0..3 {
            let at = vec3(s * (4.4 - i as f32 * 0.47), 9.35 + y, i as f32 * 2.7);
            m.limb(
                at,
                at + vec3(s * 1.7, 4.8 - 0.52 * i as f32, 2.5),
                2.55,
                0.13,
                DARK,
            );
            m.prism(
                at + vec3(s * 1.85, -0.47, 0.),
                vec3(1.63, 1.91, 1.85),
                0.42,
                VENOM,
            );
        }
    }

    m.origin += m.rotation * vec3(0., 9.25 + y, -2.62 + z);
    m.joint(
        Vec3::ZERO,
        Quat::from_rotation_z(-0.15 * m.fall)
            * Quat::from_rotation_x(
                0.13 + 0.042 * breath + 0.15 * strike + 0.18 * m.flinch - 0.15 * m.fall,
            ),
        |m| {
            m.prism(vec3(0., 0.93, 0.), vec3(14.5, 4.3, 9.3), 0.91, HIDE);
            // Keep the throat dark even when light passes between the jaws.
            m.piece(vec3(0., -2.58, -1.9), vec3(11.9, 4.7, 3.65), 0x230318);
            m.piece(vec3(0., -0.77, -4.58), vec3(12.48, 1., 1.2), GUM);
            for s in [-1., 1.] {
                // Deep orbital pits beneath swept brows, with a vertical slit.
                let eye = vec3(s * 4.43, 2.48, -4.23);
                m.prism(eye + Vec3::Z * 2.15, vec3(5.96, 5.1, 5.5), 0.78, DARK);
                m.joint(eye, Quat::from_rotation_z(s * 0.32), |m| {
                    m.piece(eye - Vec3::Z * 0.6, vec3(5.59, 3.05, 1.03), INK);
                    m.prism(eye - Vec3::Z * 1.18, vec3(3.33, 1.99, 0.49), 1.3, VENOM);
                    m.prism(
                        eye - vec3(s * 0.35, 0., 1.51),
                        vec3(0.43, 1.97, 0.21),
                        2.1,
                        0x0b0516,
                    );
                });
                m.limb(
                    vec3(s * 1.22, 2.63, -5.38),
                    vec3(s * 7.53, 5.4, -4.8),
                    1.36,
                    2.16,
                    HIDE,
                );
                m.limb(
                    vec3(s * 5.5, 4.39, -3.25),
                    vec3(s * 7.81, 6.6, -0.4),
                    2.69,
                    0.15,
                    DARK,
                );
                m.limb(
                    vec3(s * 6.86, 1.4, -3.42),
                    vec3(s * 7.3, -2.92, -4.96),
                    1.93,
                    0.33,
                    DARK,
                );
                m.piece(vec3(s * 0.94, 1., -4.61), vec3(0.73, 0.92, 0.38), INK);
                for (i, len) in [1.32, 2.14, 1.76, 3.95].into_iter().enumerate() {
                    let x = 0.72 + 1.49 * i as f32;
                    let start = vec3(s * x, -0.9, -4.98);
                    m.limb(
                        start,
                        start + vec3(-s * 0.38, -len, -0.44),
                        1.23,
                        0.07,
                        TEETH,
                    );
                }
            }
            let hinge = vec3(0., -1.6, 0.16);
            m.joint(
                hinge,
                Quat::from_rotation_x(-0.094 - 0.046 * breath - strike * 0.51),
                |m| {
                    m.prism(vec3(0., -4.66, -2.4), vec3(10.49, 1.89, 5.22), 1.21, DARK);
                    m.piece(vec3(0., -3.78, -3.68), vec3(10.91, 0.89, 3.17), GUM);
                    for s in [-1., 1.] {
                        for (x, len) in [(1.52, 1.22), (2.97, 1.89), (4.34, 1.25)] {
                            let start = vec3(s * x, -3.96, -4.78);
                            m.limb(start, start + vec3(s * 0.18, len, -0.86), 1.06, 0.06, TEETH);
                        }
                    }
                },
            );
            let root = vec3(0., -2.88, -3.38);
            let fork = root
                + vec3(
                    2.6 * m.fall,
                    -0.14 - 0.44 * strike - 3.2 * m.fall,
                    -1.25 - 7.5 * strike - 6. * m.fall,
                );
            m.limb(root, fork, 1.68, 0.86, GUM);
            for s in [-1., 1.] {
                m.limb(
                    fork,
                    fork + vec3(
                        s * (0.43 + strike + m.fall),
                        0.18 + strike,
                        -0.95 - 2.65 * strike - 1.75 * m.fall,
                    ),
                    0.62,
                    0.08,
                    GUM,
                );
            }
        },
    );
}
