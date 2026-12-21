use super::*;

// Each pair gives a blade's height and reach at maturity. Keep the tallest
// blades and the outer silhouette in both models as the camera moves away.
pub(super) fn model(m: &mut Model, stage: u8, dry: bool) {
    let blades = [
        (0.61, 0.062),
        (0.48, 0.175),
        (0.54, 0.104),
        (0.33, 0.237),
        (0.57, 0.096),
        (0.41, 0.197),
        (0.50, 0.134),
        (0.29, 0.266),
        (0.38, 0.229),
        (0.46, 0.169),
        (0.32, 0.281),
        (0.28, 0.292),
        (0.52, 0.142),
        (0.25, 0.263),
        (0.42, 0.177),
        (0.23, 0.283),
        (0.35, 0.214),
    ];
    let count = (8 + 3 * stage as usize).min(if m.simplified { 12 } else { blades.len() });
    let palette = if dry {
        [0xf9d579, 0xd7a242, 0xffe599, 0xdfb059, 0xbf8939, 0xedc562]
    } else {
        [0x93d453, 0x55b85c, 0x72cf6a, 0x45aa61, 0xafdc65, 0x69bf50]
    };
    for (i, &(height, reach)) in blades[..count].iter().enumerate() {
        let v = radial(i as f32 * 2.4 + 0.41);
        let side = v.cross(Vec3::Y);
        let reach = reach * if dry { 1.07 } else { 1. };
        let root = v * (0.36 * reach);
        let mid = v * (0.53 * reach) + Vec3::Y * (0.62 * height);
        let tip = v * reach + Vec3::Y * height;
        let color = palette[i % palette.len()];
        if m.simplified {
            // Fold across the bend and widen it so thin blades stay visible.
            let edge = side * 0.037;
            m.quad(mid - edge, root, mid + edge, tip, color);
            continue;
        }
        // Twist the tapered ribbon around its bend. Both segments share the
        // same two vertices here, including when the wind bends the tip.
        let twist = v * [0.42, -0.31, 0.18, -0.53][i % 4];
        let width = if dry { 0.018 } else { 0.021 };
        let base = (side - twist) * width;
        let edge = side * (0.74 * width);
        let end = (side + twist) * 0.001;
        m.quad(root - base, root + base, mid + edge, mid - edge, color);
        m.quad(mid - edge, mid + edge, tip + end, tip - end, color);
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
