use super::*;

// A spiral separates blades when seen from above. Taller inner blades stand
// upright while outer ones bend away. Six broad blades keep the distant silhouette.
pub(super) fn model(m: &mut Model, stage: u8) {
    let count = if m.simplified { 6 } else { 8 + stage as usize };
    let palette = [0x94c937, 0x6bb432, 0xacd940, 0x72be38, 0x67ad2e];
    for i in 0..count {
        let v = radial(i as f32 * 2.4 + 0.41);
        let side = v.cross(Vec3::Y);
        let spread = i as f32 / if m.simplified { 6. } else { 10. };
        let root = v * (0.012 + spread * 0.091);
        let h = [
            0.61, 0.55, 0.59, 0.49, 0.52, 0.44, 0.39, 0.31, 0.37, 0.26, 0.29,
        ][i];
        let tip = v * (0.064 + spread * 0.219) + Vec3::Y * h;
        let width = if m.simplified { 0.060 } else { 0.040 };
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
            m.quad(ridge, mid + edge, tip, mid - edge, color);
        }
    }
}
