use super::*;

// Each husk is a tapered diamond with a slightly swollen middle.
fn grain(m: &mut Model, foot: Vec3, tip: Vec3, across: Vec3, r: f32, color: u32) {
    let mid = foot.lerp(tip, 0.51);
    let side = (tip - foot).cross(across).normalize() * r;
    let ridge = across * r;
    let ring = [mid + side, mid + ridge, mid - side, mid - ridge];
    for i in 0..4 {
        // The shared quad index buffer joins vertices 0 and 2 at the waist.
        m.quad(ring[i], tip, ring[(i + 1) % 4], foot, color);
    }
}

fn ear(m: &mut Model, base: Vec3, up: Vec3, twist: f32, ripe: bool) {
    if m.simplified {
        // A single tapered ear replaces the kernels and awns at a distance.
        let color = if ripe { 0xffca43 } else { 0xb7d746 };
        m.diamond(base + up * 0.128, vec3(0.077, 0.16, 0.077), 4, color);
        return;
    }
    let along = vec3(twist.cos(), 0., twist.sin());
    let front = along.cross(up).normalize();
    let right = up.cross(front);
    let palette = if ripe {
        [0xe18224, 0xffb52c, 0xffce44, 0xffdd66, 0xffeb92]
    } else {
        [0x669428, 0x94bd35, 0xb9d847, 0xc6de52, 0xe7ee7d]
    };
    m.tube(base, base + up * 0.225, 0.022, 0.010, 5, palette[0]);
    for sign in [-1., 1.] {
        // Alternating rows interlock along the stem. Shorter kernels at
        // the front and back give the ear volume even viewed end-on.
        for i in 0..4 {
            let foot = base + up * (0.046 * i as f32 + 0.005 * sign).max(0.);
            let reach = [0.058, 0.066, 0.059, 0.045][i];
            let tip = foot + up * 0.089 + right * sign * reach;
            grain(
                m,
                foot,
                tip,
                front,
                0.026,
                palette[1 + (i + usize::from(sign > 0.)) / 2],
            );
            let start = foot.lerp(tip, 0.77);
            let awn = tip + up * 0.066 + right * sign * 0.021;
            m.quad(
                start - right * 0.006,
                start + right * 0.006,
                awn + right * 0.001,
                awn - right * 0.001,
                palette[4],
            );
        }
        for i in 0..2 {
            let foot = base + up * (0.035 + 0.081 * i as f32);
            let tip = foot + up * 0.093 + front * sign * 0.046;
            grain(m, foot, tip, right, 0.023, palette[2 + i]);
        }
    }
    let top = base + up * 0.268;
    grain(m, base + up * 0.177, top, front, 0.024, palette[3]);
    m.quad(
        top - up * 0.02 - right * 0.006,
        top - up * 0.02 + right * 0.006,
        top + up * 0.055 + right * 0.001,
        top + up * 0.055 - right * 0.001,
        palette[4],
    );
}

pub(super) fn model(m: &mut Model, stage: u8) {
    let ripe = stage == 3;
    let (straw, leaves) = if ripe {
        (0xedab32, [0x96a627, 0xc6bd30, 0xffcf43])
    } else {
        (0x86b63c, [0x389041, 0x68b537, 0x9bd944])
    };
    for (i, (x, y, z, turn)) in [
        (-0.031, 0.61, -0.119, -0.05),
        (-0.170, 0.46, 0.031, -0.45),
        (0.161, 0.516, -0.016, 0.32),
        (0.038, 0.338, 0.156, -0.21),
    ]
    .into_iter()
    .enumerate()
    {
        let outward = vec3(x, 0., z).normalize();
        let across = outward.cross(Vec3::Y);
        let root = outward * 0.065;
        let base = vec3(x, y, z);
        let up = (Vec3::Y + outward * 0.23 + across * turn * 0.23).normalize();
        if stage > 0 {
            m.tube(
                root,
                base,
                0.021,
                0.012,
                if m.simplified { 3 } else { 5 },
                straw,
            );
        }
        // Flag leaves project in alternating directions from each stalk.
        for (j, sign) in [1., -1., 1.].into_iter().enumerate() {
            let start = if stage == 0 {
                root
            } else {
                root.lerp(base, 0.06 + j as f32 * 0.28)
            };
            let dir = (outward + across * (sign * 1.35 + turn)).normalize();
            let length = 0.254 - 0.048 * j as f32;
            let rise = if stage == 0 {
                0.41 + 0.219 * j as f32
            } else {
                0.153 + 0.04 * j as f32
            };
            let tip = start + dir * length + Vec3::Y * rise;
            m.leaf(start, tip, 0.042 - 0.005 * j as f32, leaves[j]);
        }
        if stage >= 2 {
            ear(m, base, up, turn, ripe);
        } else if stage == 1 {
            m.leaf(
                base - up * 0.05,
                base + up * 0.31 + across * 0.10,
                0.04,
                leaves[(i + 1) % 3],
            );
        }
    }
}
