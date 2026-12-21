//! A skull-faced cave hunter. A pair of hooked thumbs and split trailing
//! edges keep the wings recognizable even in silhouette.
use super::*;

const SHELL: u32 = skin(CHITIN, 0xffffff);
const DARK: u32 = skin(CHITIN, 0x9086b4);
const IVORY: u32 = skin(HORN, 0xc8dcff);
const TOOTH: u32 = skin(FANG, 0xffffff);
const ICE: u32 = glow(0x43faff);

pub(super) fn riftwing(m: &mut Model<'_>, t: f32, strike: f32) {
    let beat = t * 11.6;
    let lift = 0.66 + beat.cos() * 0.58;
    m.origin += m.rotation * vec3(0., lift, -strike * 1.4);
    m.prism(vec3(0., 7.3, 1.5), vec3(6., 7.3, 8.), 1.36, SHELL);
    m.prism(vec3(0., 9.5, 2.), vec3(8.7, 4.7, 8.3), 0.72, DARK);
    for (y, z) in [(12., 1.), (10.4, 4.)] {
        m.limb(vec3(0., y, z), vec3(0., y + 3., z + 4.2), 2.8, 0.15, IVORY);
    }
    let tail = vec3(
        (t * 4.).sin() * 2.2,
        4.7 + beat.sin() - m.fall * 5.,
        10. - m.fall * 3.,
    );
    m.limb(vec3(0., 7., 3.), tail, 3.4, 1.1, DARK);
    m.limb(
        tail,
        tail + vec3(2. * m.fall, 1.8 - 4. * m.fall, 3.3 - 2.5 * m.fall),
        2.1,
        0.14,
        IVORY,
    );
    for s in [-1., 1.] {
        let ankle = vec3(
            s * (3.3 + strike + m.fall * 2.3),
            2.5 + strike - m.fall,
            -1. - strike * 3.7 + 4. * m.fall,
        );
        m.limb(vec3(s * 2.4, 6., 1.), ankle, 2.9, 1.65, DARK);
        for toe in [-0.8, 0.8] {
            let hook = ankle + vec3(toe, -0.5, -1.8);
            m.limb(ankle, hook, 1.35, 1., IVORY);
            m.limb(hook, hook + vec3(-toe * 0.35, -1.9, 0.3), 1.08, 0.13, TOOTH);
        }
        wing(m, s, beat, strike);
    }

    // Counter the rise of the shoulders to keep the gaze steady. Tuck the
    // wings behind the head as the neck shoots forward for a bite.
    m.origin += m.rotation * vec3(0., 10.1 - lift * 0.42, -2.45 - strike * 1.6);
    let snarl = (t * 3.3).sin() * 0.045 + m.flinch * 0.25 - 0.19 * m.fall;
    m.joint(
        Vec3::ZERO,
        Quat::from_rotation_x(snarl + strike * 0.16),
        |m| {
            skull(m, snarl, strike);
        },
    );
}

fn wing(m: &mut Model<'_>, s: f32, beat: f32, strike: f32) {
    let shoulder = vec3(s * 3., 9., 1.7);
    let wrist = vec3(s * 11.5, 14.4, 1.);
    // Narrow the stroke during a dive to keep the spurs clear of the legs.
    let stroke = beat.sin() * (0.43 - strike * 0.17) - strike * 0.08 - (0.67 + 0.17 * s) * m.fall;
    let wing = Quat::from_rotation_y(-s * strike * 0.48) * Quat::from_rotation_z(s * stroke);
    m.joint(shoulder, wing, |m| {
        let root = vec3(s * 2.8, 5.2, 3.7);
        let elbow = vec3(s * 7.1, 2.4, 6.);
        m.membrane(shoulder, root, wrist, skin(WEB, 0xc2beff));
        m.membrane(root, elbow, wrist, skin(WEB, 0xffffff));
        m.limb(shoulder, wrist, 2.85, 1.75, SHELL);
        let thumb = wrist + vec3(s * 0.4, 2.4, -0.6);
        m.limb(wrist, thumb, 2., 1.15, DARK);
        m.limb(thumb, thumb + vec3(-s, 1.2, -1.35), 1.21, 0.1, IVORY);

        // The elbow is the seam shared by the two webs. Rotate around it
        // so the hand can lag the shoulder without tearing that seam.
        let axis = (elbow - wrist).normalize();
        let fold = s * ((beat - 1.1).sin() * 0.42 + strike * 0.35 - (1.26 + 0.18 * s) * m.fall);
        m.joint(wrist, Quat::from_axis_angle(axis, fold), |m| {
            let middle = vec3(s * 14.4, 2.5, 6.4);
            let outer = vec3(s * 20.8, 5.2, 5.);
            let tip = vec3(s * 23., 11.7, 2.9);
            let edge = [
                elbow,
                vec3(s * 9.6, 6.8, 5.2),
                vec3(s * 10.9, 5.4, 5.6),
                vec3(s * 11.55, 9.9, 3.2),
                middle,
                vec3(s * 16.5, 7.7, 4.5),
                outer,
                vec3(s * 20., 8.5, 3.75),
                tip,
            ];
            for (i, pair) in edge.windows(2).enumerate() {
                let tint = if i % 2 == 0 { 0xf2c4fa } else { 0xccaaff };
                m.membrane(pair[0], pair[1], wrist, skin(WEB, tint));
            }
            for finger in [elbow, middle, outer] {
                m.limb(wrist, finger, 1.45, 0.62, DARK);
                m.limb(finger, finger + vec3(s * 0.3, -1.4, -0.6), 0.72, 0.1, IVORY);
            }
            m.limb(wrist, tip, 2., 0.23, SHELL);
            m.limb(wrist - Vec3::Z, tip - Vec3::Z * 0.25, 0.54, 0.09, ICE);
        });
    });
}

fn skull(m: &mut Model<'_>, snarl: f32, strike: f32) {
    m.prism(vec3(0., 0.45, 0.2), vec3(9.9, 6.7, 7.2), 0.89, SHELL);
    m.piece(vec3(0., 0.4, -3.4), vec3(9.1, 4., 1.6), 0x100b21);
    m.prism(vec3(0., 1.6, -4.15), vec3(0.94, 4.8, 1.35), 2.45, IVORY);
    m.prism(
        vec3(0., -0.56, -4.94),
        vec3(1.17, 1.42, 0.81),
        0.45,
        0x12091e,
    );

    // Both rows of teeth stand out against the dark throat. The lower
    // fangs follow the jaw as it pivots inside the cheek plates.
    m.prism(
        vec3(0., -2.85, -2.65),
        vec3(5.8, 3.85, 3.),
        1.22,
        skin(FLESH, 0x471342),
    );
    m.piece(
        vec3(0., -1.16, -4.25),
        vec3(7.5, 0.83, 1.3),
        skin(FLESH, 0xfcc0ce),
    );
    let hinge = vec3(0., -2., -0.55);
    m.joint(hinge, Quat::from_rotation_x(snarl - strike * 0.53), |m| {
        m.prism(vec3(0., -4.35, -2.65), vec3(5.55, 1.5, 4.3), 1.23, DARK);
        m.piece(
            vec3(0., -3.77, -4.24),
            vec3(5.8, 0.92, 1.46),
            skin(FLESH, 0xffffff),
        );
        for s in [-1., 1.] {
            for x in [0.85, 2.15] {
                m.limb(
                    vec3(s * x, -3.71, -4.7),
                    vec3(s * (x + 0.2), -2.52, -5.),
                    0.77,
                    0.11,
                    TOOTH,
                );
            }
        }
    });
    for s in [-1., 1.] {
        let ear = vec3(s * 3.65, 1.7, 0.3);
        let end = vec3(s * 6.45, 7.95, 1.8);
        m.limb(ear, end, 3.9, 0.27, DARK);
        m.limb(
            ear - Vec3::Z * 1.61,
            end - vec3(s * 0.19, 1., 0.92),
            1.84,
            0.15,
            skin(WEB, 0xffb6ef),
        );
        m.limb(
            vec3(s * 4.4, -0.5, -2.45),
            vec3(s * 5.96, -4.55, -1.63),
            2.45,
            0.11,
            SHELL,
        );

        // Each orbital ridge extends past the temple in a swept blade.
        m.limb(
            vec3(s * 0.62, 1.26, -4.48),
            vec3(s * 5.13, 3.08, -3.61),
            1.45,
            2.,
            IVORY,
        );
        m.limb(
            vec3(s * 4.86, 2.86, -3.57),
            vec3(s * 6.8, 4.4, -1.),
            2.02,
            0.18,
            IVORY,
        );
        m.limb(
            vec3(s * 1., 0.02, -4.36),
            vec3(s * 4.08, 1.23, -4.37),
            0.6,
            1.47,
            ICE,
        );
        m.limb(
            vec3(s * 2.77, -0.04, -4.96),
            vec3(s * 2.77, 1.4, -4.96),
            0.12,
            0.48,
            0x08051a,
        );
        m.limb(
            vec3(s * 4.23, 0.45, -3.63),
            vec3(s * 3.26, -2.73, -4.21),
            1.54,
            0.37,
            IVORY,
        );
        m.limb(
            vec3(s * 2.9, -1., -4.65),
            vec3(s * 2.44, -4.28 - strike, -5.63),
            1.29,
            0.1,
            TOOTH,
        );
        for (x, y) in [(0.52, -2.13), (1.52, -2.67)] {
            m.limb(
                vec3(s * x, -1.25, -4.74),
                vec3(s * x, y, -5.1),
                0.91,
                0.12,
                TOOTH,
            );
        }
    }
}
