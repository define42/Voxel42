use super::*;

// A spiral separates blades when seen from above. Taller inner blades stand
// upright while outer ones bend away. Six broad blades keep the distant silhouette.
pub(super) fn model(m: &mut Model, stage: u8, dry: bool) {
    let count = if m.simplified { 6 } else { 8 + stage as usize };
    let palette = if dry {
        [0xf9d579, 0xd7a242, 0xffe599, 0xdfb059, 0xbf8939]
    } else {
        [0x94c937, 0x6bb432, 0xacd940, 0x72be38, 0x67ad2e]
    };
    for i in 0..count {
        let v = radial(i as f32 * 2.4 + 0.41);
        let side = v.cross(Vec3::Y);
        let spread = i as f32 / if m.simplified { 6. } else { 10. };
        let root = v * (0.012 + spread * 0.091);
        let h = [
            0.61, 0.55, 0.59, 0.49, 0.52, 0.44, 0.39, 0.31, 0.37, 0.26, 0.29,
        ][i];
        // The narrow straw blades curl outwards at their sun-bleached tips.
        let tip = v * (0.064 + spread * if dry { 0.249 } else { 0.219 }) + Vec3::Y * h;
        let width = if m.simplified {
            0.060
        } else if dry {
            0.031
        } else {
            0.040
        };
        let mid = root.lerp(tip, 0.62) - v * (0.016 + spread * 0.032);
        let ridge = mid - v * 0.023;
        let color = palette[i % palette.len()];
        for dir in [-1., 1.] {
            let edge = side * dir * width;
            let end = if m.simplified { tip } else { ridge };
            m.quad(root, root + edge, mid + edge * 0.78, end, color);
        }
        if !m.simplified {
            let edge = side * width * 0.78;
            let end = if dry {
                [0xffe599, 0xf9d579][i % 2]
            } else {
                color
            };
            m.quad(ridge, mid + edge, tip, mid - edge, end);
        }
    }
}

// Marsh reeds keep a tight, upright fan around their taller spikes.
// Seed heads ripen from pale green to copper as the plant matures.
pub(super) fn reeds(m: &mut Model, stage: u8) {
    let count = if m.simplified { 5 } else { 4 + stage as usize };
    for i in 0..count {
        let dir = radial(i as f32 * 2.4);
        let height = [0.60, 0.52, 0.45, 0.54, 0.38, 0.43, 0.30][i];
        let root = dir * 0.035;
        let tip = dir * (0.11 + 0.027 * i as f32) + Vec3::Y * height;
        let side = Vec3::Y.cross(dir) * if m.simplified { 0.046 } else { 0.029 };
        let color = [0x84b843, 0x428e60, 0x61ad67, 0x379366][i % 4];
        let knee = root.lerp(tip, 0.63) - dir * 0.048;
        if m.simplified {
            m.quad(root, knee - side, tip, knee + side, color);
        } else {
            let ridge = knee - dir * 0.014;
            for edge in [side, -side] {
                m.quad(root, root + edge, knee + edge * 0.72, ridge, color);
            }
            m.quad(ridge, knee - side * 0.72, tip, knee + side * 0.72, color);
        }
    }
    if stage < 2 {
        return;
    }
    let stems = if m.simplified || stage == 2 { 1 } else { 2 };
    for i in 0..stems {
        let x = if i == 0 { -0.07 } else { 0.13 };
        let head = vec3(x, 0.53 - 0.075 * i as f32, -0.25 * x);
        m.tube(Vec3::ZERO, head, 0.014, 0.009, 3, 0xabb759);
        let color = if stage == 3 { 0xa45530 } else { 0xacc85b };
        let radius = if m.simplified { 0.041 } else { 0.029 };
        m.diamond(
            head,
            vec3(radius, 0.084, radius),
            if m.simplified { 3 } else { 4 },
            color,
        );
    }
}
