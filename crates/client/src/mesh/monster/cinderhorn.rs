//! A living furnace beneath a split skull. All measurements are in sixteenths.
use super::*;

const SLAG: u32 = skin(BASALT, 0xffffff);
const HIDE: u32 = skin(OXIDE, 0xffffff);
const IVORY: u32 = skin(HORN, 0xffe6c6);
const TOOTH: u32 = skin(FANG, 0xffffff);
const GUM: u32 = skin(FLESH, 0xffffff);
const SOOT: u32 = 0x190f1c;
const FIRE: u32 = glow(0xff4a09);

pub(super) fn cinderhorn(m: &mut Model<'_>, t: f32, distance: f32, pace: f32, strike: f32) {
    let gait = distance * 3.4;
    let breath = (t * 2.7).sin();
    let heave = (gait * 2.).cos() * pace * 0.47 + breath * 0.23;
    let brace = strike * (1. - pace);
    // Alternate diagonal pairs of hooves. Brace low, with front hooves
    // planted wide, before the rush carries the shoulders forward.
    for s in [-1., 1.] {
        for end in [-1., 1.] {
            let front = end < 0.;
            let stance = if front { 6.5 + brace } else { 5.2 };
            let swing = s * end * pace;
            let hoof = vec3(
                s * stance + m.fall * 1.1,
                1.6 + (swing * gait.cos()).max(0.) * 2.4 + (2. + s) * m.fall,
                1.2 + end * 5.9 + swing * gait.sin() * 2.4 + end * (4.4 + 1.5 * s) * m.fall,
            );
            let hip = vec3(s * (stance - 0.5), 12. + heave - brace, 1.2 + end * 5.);
            let knee = hip.lerp(hoof, 0.56) + Vec3::Z * end * 1.4;
            m.limb(hip, knee, if front { 6.8 } else { 5.7 }, 4.5, HIDE);
            m.limb(knee + Vec3::Y * 0.8, hoof, 4.9, 3.3, SLAG);
            m.prism(hoof - Vec3::Z * 0.5, vec3(5., 3.2, 5.5), 0.74, SOOT);
            m.limb(
                hoof - Vec3::Z * 2.6,
                hoof - vec3(0., 1.52, 3.3),
                0.42,
                0.19,
                FIRE,
            );
        }
    }

    m.origin += m.rotation * Vec3::Y * (heave - brace);
    m.piece(vec3(0., 11.6, 1.1), vec3(14.2, 10.2, 17.6), HIDE);
    m.piece(vec3(0., 16., 0.7), vec3(15.6, 5., 14.8), FIRE);
    // Interlocking plates over the flanks, tallest over the withers.
    for i in 0..3 {
        let y = 16.4 - i as f32 * 0.9;
        let z = -4. + i as f32 * 5.5;
        let w = 19. - i as f32 * 1.4;
        m.prism(vec3(0., y, z), vec3(w, 9.6, 5.25), 0.79, SLAG);
        m.limb(
            vec3(0., y + 3., z),
            vec3(0., y + 9.15, z + 3.),
            4.7,
            0.3,
            HIDE,
        );
        for s in [-1., 1.] {
            m.limb(
                vec3(s * (w * 0.5 - 2.), y + 1., z),
                vec3(s * (w * 0.5 + 2.6), y + 6.5, z + 2.8),
                3.8,
                0.34,
                SLAG,
            );
        }
    }
    let tail = vec3((t * 3.9).sin() * 2.8, 12., 11.);
    m.limb(vec3(0., 12., 8.), tail, 2.2, 1.4, SOOT);
    m.limb(tail - Vec3::Y, tail + vec3(0., 5., 0.), 2.8, 0.18, HIDE);

    // Lower the skull to bring the swept horns level with the target.
    let lunge = strike * strike;
    m.origin += m.rotation * vec3(0., 14.2 - strike * 1.4, -2.8 - lunge * 1.7);
    let pitch = 0.1 + breath * 0.035 - strike * 0.38 + m.flinch * 0.2 - m.fall * 0.43;
    m.joint(Vec3::ZERO, Quat::from_rotation_x(pitch), |m| {
        skull(m);
        jaw(m, 0.045 + breath * 0.04 + 0.35 * strike + 0.24 * m.fall);
    });
}

fn skull(m: &mut Model<'_>) {
    m.piece(Vec3::ZERO, vec3(14., 9.8, 8.6), HIDE);
    m.prism(vec3(0., 4.8, -0.75), vec3(15., 4.7, 8.2), 0.71, SLAG);
    // Bone splinters frame a vertical fissure above the nose.
    m.prism(vec3(0., 3.2, -4.9), vec3(1.7, 7.4, 1.6), 2.45, IVORY);
    m.prism(vec3(0., 3.8, -5.9), vec3(0.25, 4.7, 0.55), 4.2, FIRE);
    for s in [-1., 1.] {
        let root = vec3(s * 5.4, 3.9, -0.6);
        let elbow = vec3(s * 10.3, 5.4, -2.6);
        let bend = vec3(s * 10.7, 8.6, -5.3);
        let tip = vec3(s * 8.1, 10.35, -8.2);
        m.limb(root, elbow, 5.9, 4.3, SLAG);
        m.limb(elbow - vec3(s * 0.35, 0.82, -0.4), bend, 4.4, 2.9, IVORY);
        m.limb(bend - vec3(0., 0.75, -0.5), tip, 3.1, 0.21, TOOTH);

        let socket = vec3(s * 4.1, 1.32, -4.52);
        m.joint(socket, Quat::from_rotation_z(s * 0.4), |m| {
            m.piece(socket, vec3(5.75, 4.4, 1.15), SOOT);
            m.prism(socket - Vec3::Z * 0.63, vec3(3.1, 1.58, 0.45), 1.33, FIRE);
            m.piece(
                socket - vec3(s * 0.38, 0., 0.93),
                vec3(0.58, 1.5, 0.22),
                glow(0xffdf7c),
            );
        });
        m.limb(
            vec3(s * 1.25, 1.3, -5.5),
            vec3(s * 7.55, 4.7, -4.8),
            1.54,
            2.5,
            SLAG,
        );
        m.limb(
            vec3(s * 6.6, 0.8, -3.8),
            vec3(s * 5.6, -4.2, -5.3),
            2.7,
            0.4,
            IVORY,
        );
    }
    m.prism(vec3(0., -1.55, -5.74), vec3(9.4, 3.35, 4.74), 0.83, SLAG);
    m.piece(vec3(0., -4.4, -5.2), vec3(9., 3.4, 3.), 0x280819);
    m.piece(vec3(0., -3.24, -6.4), vec3(8.9, 0.68, 2.8), GUM);
    for s in [-1., 1.] {
        m.piece(vec3(s * 2.3, -1.65, -8.), vec3(2.4, 1.86, 0.66), SOOT);
        m.piece(vec3(s * 2.3, -1.82, -8.38), vec3(1.43, 0.77, 0.22), FIRE);
        m.limb(
            vec3(s * 3.2, -3.1, -7.52),
            vec3(s * 2.92, -6.24, -7.8),
            1.49,
            0.13,
            TOOTH,
        );
        m.limb(
            vec3(s * 1.25, -3.1, -7.38),
            vec3(s * 1.14, -4.75, -7.58),
            1.1,
            0.14,
            IVORY,
        );
    }
}

fn jaw(m: &mut Model<'_>, opening: f32) {
    // Hooked tusks move with the mandible as the throat opens.
    m.joint(vec3(0., -3.3, -1.8), Quat::from_rotation_x(-opening), |m| {
        m.piece(vec3(0., -6.2, -4.65), vec3(10., 2.15, 6.35), SLAG);
        m.piece(vec3(0., -5.3, -5.9), vec3(7.7, 0.93, 3.45), GUM);
        for s in [-1., 1.] {
            let bend = vec3(s * 5.55, -4., -8.3);
            m.limb(vec3(s * 4.1, -6.3, -6.4), bend, 2.18, 1.45, IVORY);
            m.limb(
                bend - Vec3::Y * 0.38,
                vec3(s * 4.76, -1.48, -8.9),
                1.56,
                0.12,
                TOOTH,
            );
            m.limb(
                vec3(s * 1.98, -5.36, -7.2),
                vec3(s * 2.1, -4.23, -7.5),
                0.96,
                0.11,
                TOOTH,
            );
        }
    });
}
