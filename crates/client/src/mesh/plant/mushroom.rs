use super::*;

pub(super) fn model(m: &mut Model, stage: u8) {
    // The stalk broadens at the base. The cap gradually opens to show gills.
    let g = f32::from(stage) / 3.;
    let axis = |y: f32| vec3(0.022 * (y * 7.).sin(), y, 0.);
    let stem = [
        (0., 0.119),
        (0.055, 0.137),
        (0.115, 0.121),
        (0.237, 0.078),
        (0.286, 0.096),
        (0.341, 0.079),
    ];
    let stem_scale = 1.27 - 0.27 * g;
    let spread = 0.66 + 0.34 * g;
    if m.simplified {
        m.tube(
            Vec3::ZERO,
            axis(0.31),
            0.129 * stem_scale,
            0.074 * stem_scale,
            5,
            0xffdb9c,
        );
    } else {
        for (j, pair) in stem.windows(2).enumerate() {
            let [(a, r), (b, s)] = [pair[0], pair[1]];
            let (r, s) = (r * stem_scale, s * stem_scale);
            for i in 0..10 {
                let u = radial(angle(i, 10));
                let v = radial(angle(i + 1, 10));
                let col = [0xe3aa71, 0xffdb9c, 0xffebbd, 0xefbc83, 0xc58459][j];
                let normal = (u + v) * 0.5 + Vec3::Y * ((r - s) / (b - a));
                m.face(
                    [
                        axis(a) + u * r,
                        axis(a) + v * r,
                        axis(b) + v * s,
                        axis(b) + u * s,
                    ],
                    normal,
                    col,
                );
            }
        }
    }

    let sides = if m.simplified { 8 } else { 14 };
    let rings: &[usize] = if m.simplified {
        &[0, 3, 5, 6]
    } else {
        &[0, 1, 2, 3, 4, 5, 6]
    };
    let profile = [
        (0.063, 0.298),
        (0.244, 0.236),
        (0.303, 0.256),
        (0.310, 0.278),
        (0.244, 0.398),
        (0.135, 0.473),
        (0., 0.496),
    ];
    let point = |i: usize, j: usize| {
        let (r, y) = profile[j];
        let a = angle(i, sides);
        vec3(0.009, y + (a * 3. + 1.).cos() * 0.008 * (r / 0.32), 0.) + radial(a) * r * spread
    };
    for edge in rings.windows(2) {
        let j = edge[0];
        let k = edge[1];
        for i in 0..sides {
            let q = if k == 6 {
                // Pair the triangles at the crown so each quad has four distinct vertices.
                if i % 2 == 1 {
                    continue;
                }
                [point(i, k), point(i, j), point(i + 1, j), point(i + 2, j)]
            } else {
                [point(i, j), point(i + 1, j), point(i + 1, k), point(i, k)]
            };
            let n = (q[3] - q[1]).cross(q[2] - q[0]);
            let colors = [
                if i % 2 == 0 { 0xfdcb91 } else { 0xdb9864 },
                0xffda99,
                0xff9556,
                0xe8352b,
                0xff492b,
                0xff6542,
            ];
            m.face(q, n, colors[j]);
            if (j == 3 && i % 3 == 0) || (j == 4 && i % 2 == 1) {
                let normal = n.normalize();
                let c = q.iter().copied().sum::<Vec3>() * 0.25 + normal * 0.004;
                let horizontal = (q[1] - q[0]).normalize();
                let vertical = horizontal.cross(normal);
                let r = [0.036, 0.027, 0.019, 0.022][(i + j) % 4] * spread;
                let spot = |k| {
                    let t = angle(k, 6);
                    c + (horizontal * t.cos() + vertical * t.sin()) * r
                };
                for k in [0, 3] {
                    m.face(
                        [spot(k), spot(k + 1), spot(k + 2), spot(k + 3)],
                        normal,
                        0xfff0bf,
                    );
                }
            }
        }
    }
}
