use super::*;

// Dry-country berry bushes have open, thorny forks and narrow olive leaves.
// Preserve the pale buds and red fruit that signal when to harvest.
pub(super) fn scrub(m: &mut Model, stage: u8) {
    let fork = vec3(-0.027, 0.235, 0.011);
    let sides = if m.simplified { 3 } else { 5 };
    m.tube(Vec3::ZERO, fork, 0.048, 0.026, sides, 0x815338);
    let shoots = if stage == 0 { 1 } else { 4 };
    for i in 0..shoots {
        let dir = radial(angle(i, 3) + 0.25);
        let side = dir.cross(Vec3::Y);
        let start = fork * (1. - i as f32 * 0.14);
        let (reach, height) = [(0.064, 0.635), (0.29, 0.425), (0.245, 0.524), (0.26, 0.375)][i];
        let end = dir * reach + Vec3::Y * height;
        m.tube(start, end, 0.031, 0.014, sides, 0x98633c);
        let spine = end + dir * 0.072 + Vec3::Y * 0.141;
        if m.simplified && i != 0 {
            m.leaf(end, spine, 0.026, 0xe7bd7a);
        } else {
            m.tube(end, spine, 0.014, 0.0015, 3, 0xe7bd7a);
        }
        for sign in [-1., 1.] {
            let across = side * sign;
            let tip = end + dir * 0.09 + across * 0.177 + Vec3::Y * (0.065 + sign * 0.04);
            let color = if sign < 0. { 0x929833 } else { 0xb4bf48 };
            m.leaf(end, tip, 0.053, color);
            if !m.simplified {
                let joint = start.lerp(end, 0.56 + sign * 0.16);
                let thorn = joint + across * 0.113 + Vec3::Y * 0.057;
                m.tube(joint, thorn, 0.017, 0.0015, 3, 0xe4c383);
                m.leaf(joint, joint + across * 0.155 + dir * 0.106, 0.047, 0x78873a);
                m.leaf(
                    end,
                    end - dir * 0.105 + across * 0.083 + Vec3::Y * 0.10,
                    0.034,
                    color,
                );
            }
        }
        if i != 0 && stage >= 2 {
            let berry = end + dir * 0.044;
            let (r, color) = if stage == 3 {
                (0.063, 0xf13b26)
            } else {
                (0.038, 0xffe7a5)
            };
            if m.simplified {
                m.diamond(berry, Vec3::splat(r), 3, color);
            } else {
                m.orb(berry, Vec3::splat(r), 6, color);
                m.orb(
                    berry + (side - Vec3::Y) * r,
                    Vec3::splat(0.82 * r),
                    4,
                    color,
                );
            }
        }
    }
}

// Three offset fruiting branches surround an upright shoot. Darker inner
// foliage carries the volume, with folded leaves defining the silhouette.
pub(super) fn model(m: &mut Model, stage: u8) {
    let up = Vec3::Y;
    let radial = |angle: f32| vec3(angle.sin(), 0., angle.cos());
    let bend = vec3(-0.027, 0.235, -0.012);
    let crown = vec3(0.026, 0.602, -0.027);
    let phase = 0.35;
    let sides = if m.simplified { 3 } else { 5 };

    m.tube(Vec3::ZERO, bend, 0.052, 0.035, sides, 0x835032);
    m.tube(bend, crown, 0.036, 0.014, sides, 0x816337);

    // The youngest shoot only has its top rosette.
    for (i, (height, color)) in [
        (0.720, 0xa2db43),
        (0.662, 0x7ccf38),
        (0.781, 0xb9e84f),
        (0.694, 0x5bb447),
        (0.752, 0x97db36),
    ]
    .into_iter()
    .enumerate()
    {
        let outward = radial(phase + TAU * i as f32 / 5.);
        let tip = crown + outward * (0.22 + 0.033 * (i % 2) as f32);
        m.leaf(crown - up * 0.028, tip.with_y(height), 0.091, color);
    }
    if stage == 0 {
        return;
    }

    if m.simplified {
        m.diamond(vec3(0., 0.424, 0.), vec3(0.418, 0.319, 0.411), 7, 0x2d9842);
        if stage >= 2 {
            for (a, h) in [(-0.82, 0.451), (0.75, 0.575), (3.03, 0.52)] {
                let p = radial(a) * 0.357 + up * h;
                let color = if stage == 3 { 0xf32a34 } else { 0xffedb5 };
                let r = if stage == 3 { 0.1 } else { 0.053 };
                m.diamond(p, vec3(r, r * 1.25, r), 5, color);
            }
        }
        return;
    }
    m.orb(vec3(0., 0.422, 0.), vec3(0.285, 0.248, 0.259), 6, 0x1b7049);
    for i in 0..7 {
        let outward = radial(0.10 + TAU * i as f32 / 7.);
        let low = if i % 2 == 0 { 0.228 } else { 0.309 };
        let color = [0x328c45, 0x5da836, 0x1e8a52][i % 3];
        m.leaf(bend + up * 0.145, outward * 0.398 + up * low, 0.119, color);
    }

    for (index, (angle, height)) in [(-0.82, 0.458), (0.75, 0.569), (3.03, 0.521)]
        .into_iter()
        .enumerate()
    {
        let outward = radial(angle);
        let side = up.cross(outward);
        let branch = outward * 0.204 + up * height;
        m.tube(bend, branch, 0.028, 0.013, 4, 0x754533);
        m.orb(branch, vec3(0.175, 0.156, 0.161), 6, 0x2d9244);
        // A pair of wide lateral leaves and one brighter leaf above the fruit.
        let base = branch - outward * 0.063;
        m.leaf(
            base,
            branch + side * 0.300 + outward * 0.083 + up * 0.015,
            0.103,
            0x69bd34,
        );
        m.leaf(
            base,
            branch - side * 0.298 + outward * 0.070 + up * 0.109,
            0.113,
            0x48a844,
        );
        m.leaf(
            branch,
            branch + outward * 0.193 + up * 0.160 - side * 0.029,
            0.092,
            0x96d73b,
        );
        if stage == 1 {
            continue;
        }

        let truss = branch + outward * 0.143;
        m.tube(
            branch + up * 0.059,
            truss + up * 0.036,
            0.012,
            0.009,
            3,
            0x588832,
        );
        // Small pale buds become three plump berries, with one hanging lower.
        for (i, (across, drop, depth, red)) in [
            (-0.058, 0.000, 0.008, 0xff5241),
            (0.056, 0.012, 0.000, 0xf52538),
            (0.000, 0.103, 0.027, 0xd81239),
        ]
        .into_iter()
        .enumerate()
        {
            let ripe = stage == 3;
            let offset = side * across - up * drop + outward * depth;
            let center = truss + offset * if ripe { 1. } else { 0.48 };
            let r = if ripe { 0.066 } else { 0.031 };
            let color = if ripe {
                red
            } else {
                [0xffedb5, 0xd8ea78][(index + i) % 2]
            };
            m.orb(center, vec3(r, r * 1.08, r), 6, color);
        }
    }
}
