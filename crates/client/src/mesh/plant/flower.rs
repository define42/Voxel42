use super::*;

pub(super) fn model(m: &mut Model, stage: u8) {
    let bend = vec3(-0.044, 0.31, 0.01);
    let head = vec3(0.018, 0.557, 0.);
    let sides = if m.simplified { 3 } else { 6 };
    m.tube(Vec3::ZERO, bend, 0.026, 0.021, sides, 0x628f34);
    m.tube(bend, head, 0.023, 0.019, sides, 0x89ae36);
    for (a, h, r, rise, color) in [
        (0.12, 0.11, 0.236, 0.086, 0x548d31),
        (3.48, 0.16, 0.244, 0.115, 0x85bc36),
        (1.83, 0.235, 0.206, 0.05, 0x6dad2e),
        (5.4, 0.328, 0.191, 0.12, 0x89bc36),
        (2.73, 0.377, 0.202, 0.066, 0x97c839),
    ] {
        let base = if h < bend.y {
            Vec3::ZERO.lerp(bend, h / bend.y)
        } else {
            bend.lerp(head, (h - bend.y) / (head.y - bend.y))
        };
        m.leaf(base, base + radial(a) * r + Vec3::Y * rise, 0.070, color);
    }

    if stage <= 1 {
        let bud = vec3(0.121, 0.153, 0.12);
        if m.simplified {
            m.diamond(head, bud, 5, if stage == 0 { 0x87b931 } else { 0xffb636 });
        } else {
            m.orb(head, bud, 8, 0x87b931);
            if stage == 1 {
                m.orb(head + Vec3::Y * 0.094, Vec3::splat(0.094), 6, 0xffb636);
            }
        }
        return;
    }

    // Tilt the disk toward the sun. The outer petals unfurl at maturity.
    let normal = vec3(0.07, 0.734, 0.676).normalize();
    let x = Vec3::Y.cross(normal).normalize();
    let y = normal.cross(x);
    let direction = |a: f32| x * a.cos() + y * a.sin();
    for i in 0..12 {
        let u = direction(angle(i, 12));
        let side = normal.cross(u);
        let spread = if i % 2 == 1 { 0.92 } else { 1. };
        let curl = if stage == 2 { 0.05 } else { 0. };
        let base = head + u * 0.036;
        let middle = head + u * 0.128 * spread + normal * (0.003 + curl * 0.28);
        let tip = head
            + u * (0.24 - curl * 0.56) * spread
            + normal * (0.009 + (i as f32 * 1.76).cos() * 0.028 + curl);
        let gold = if i % 2 == 0 { 0xffca2d } else { 0xffdf55 };
        if m.simplified {
            let wing = side * 0.073;
            m.face([base, middle + wing, tip, middle - wing], normal, gold);
            continue;
        }
        let ridge = middle + normal * 0.026;
        let end = tip - normal * 0.008 - u * 0.037;
        for sign in [-1., 1.] {
            let edge = middle + side * sign * 0.059;
            let far = end + side * sign * 0.046;
            m.face(
                [base, edge, far, ridge],
                normal - sign * side * 0.44,
                if i % 2 == 0 { 0xff9a0b } else { 0xffb51a },
            );
        }
        m.face(
            [ridge, end + side * 0.046, tip, end - side * 0.046],
            normal + u * 0.2,
            gold,
        );
    }
    let disk = head + normal * 0.034;
    if m.simplified {
        m.diamond(disk, Vec3::splat(0.093), 6, 0x963811);
        return;
    }
    m.orb(head - normal * 0.014, Vec3::splat(0.081), 8, 0x719722);
    m.orb(disk, Vec3::splat(0.087), 10, 0x8e3617);
    for i in 0..9 {
        let p = head + direction(angle(i, 9)) * 0.059 + normal * 0.10;
        m.diamond(p, Vec3::splat(0.016), 4, 0xffad24);
    }
    m.orb(head + normal * 0.1, Vec3::splat(0.034), 6, 0xc7580d);
}
